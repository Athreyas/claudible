//! Kokoro neural voice with automatic fallback to macOS `say`.
pub mod audio;
pub mod infer;
pub mod phonemize;
mod proc;
pub mod tokens;
pub mod voices;

use super::{Engine, SayEngine};
use crate::config::{Config, EngineKind};
use crate::log::log;
use crate::models::{self, ModelFiles};
use crate::paths::Paths;
use crate::{Result, SezitError};
use phonemize::{Espeak, EspeakCli, Phonemizer};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use voices::{list_voices, Styles, VoiceFile, STYLE_DIM};

pub const DEFAULT_VOICE: &str = "af_heart";

/// Tokens + style + speed -> mono samples at 24 kHz.
pub trait Synth: Send + Sync {
    fn synth(&self, tokens: &[i64], style: &[f32], speed: f32) -> Result<Vec<f32>>;
}

/// Plays finished audio, blocking until it ends.
pub trait Player: Send + Sync {
    fn play(&self, samples: &[f32], sample_rate: u32) -> Result<()>;
}

/// Style source used by `with_parts` until `with_styles` replaces it.
struct FlatStyles;
impl Styles for FlatStyles {
    fn style_for(&self, _voice: &str, _n: usize) -> Result<Vec<f32>> {
        Ok(vec![0.0; STYLE_DIM])
    }
}

pub struct KokoroEngine {
    synth: Box<dyn Synth>,
    phonemizer: Box<dyn Phonemizer>,
    player: Box<dyn Player>,
    fallback: Box<dyn Engine>,
    styles: Box<dyn Styles>,
    voice: String,
    speed: f32,
    log: Option<Paths>,
}

/// The parts of the engine the render worker thread borrows.
struct Renderer<'a> {
    phonemizer: &'a dyn Phonemizer,
    styles: &'a dyn Styles,
    synth: &'a dyn Synth,
    voice: &'a str,
    speed: f32,
}

impl Renderer<'_> {
    /// One chunk to audio. `None` when it has nothing speakable.
    fn render(&self, chunk: &str) -> Result<Option<Vec<f32>>> {
        let phonemes = self.phonemizer.phonemize(chunk)?;
        let mut audio: Vec<f32> = Vec::new();
        for piece in tokens::split_phonemes(&phonemes, tokens::MAX_TOKENS) {
            let ids = tokens::tokenize(&piece);
            let style = self.styles.style_for(self.voice, ids.len() - 2)?;
            let samples = self.synth.synth(&ids, &style, self.speed)?;
            audio.extend_from_slice(audio::trim_silence(&samples));
        }
        Ok((!audio.is_empty()).then_some(audio))
    }
}

fn clamp_speed(s: f32) -> f32 {
    if s.is_nan() {
        1.0
    } else {
        s.clamp(0.5, 2.0)
    }
}

impl KokoroEngine {
    /// Cheap: nothing is loaded until the first `speak`.
    pub fn new(cfg: &Config, paths: &Paths, files: &ModelFiles, espeak: PathBuf) -> Self {
        let available = list_voices(files);
        let voice = if available.is_empty() || available.contains(&cfg.kokoro_voice) {
            cfg.kokoro_voice.clone()
        } else {
            log(
                paths,
                &format!(
                    "kokoro voice '{}' is not in the voices file; using {DEFAULT_VOICE}",
                    cfg.kokoro_voice
                ),
            );
            DEFAULT_VOICE.to_string()
        };
        Self::with_parts(
            Box::new(infer::OrtSynth::new(files.model.clone())),
            Box::new(EspeakCli::new(espeak).with_log(paths.clone())),
            Box::new(audio::AfplayPlayer::new(paths.state_dir.clone())),
            Box::new(say_engine(cfg)),
            voice,
            cfg.speed.kokoro(),
        )
        .with_styles(Box::new(VoiceFile::new(files.voices.clone())))
        .with_log(paths.clone())
    }

    pub fn with_parts(
        synth: Box<dyn Synth>,
        phonemizer: Box<dyn Phonemizer>,
        player: Box<dyn Player>,
        fallback: Box<dyn Engine>,
        voice: String,
        speed: f32,
    ) -> Self {
        Self {
            synth,
            phonemizer,
            player,
            fallback,
            styles: Box::new(FlatStyles),
            voice,
            speed: clamp_speed(speed),
            log: None,
        }
    }

    pub fn with_styles(mut self, styles: Box<dyn Styles>) -> Self {
        self.styles = styles;
        self
    }

    pub fn with_log(mut self, paths: Paths) -> Self {
        self.log = Some(paths);
        self
    }

    pub fn voice(&self) -> &str {
        &self.voice
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    fn note(&self, msg: &str) {
        if let Some(p) = &self.log {
            log(p, msg);
        }
    }
}

/// A caught panic as the error the fallback path logs.
fn panic_error(what: &str, payload: Box<dyn std::any::Any + Send>) -> SezitError {
    let why = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into());
    SezitError::new(
        what,
        format!("internal error: {why}"),
        "Report this; sezit falls back to the `say` voice meanwhile",
    )
}

impl KokoroEngine {
    /// Render and play `chunks`. Returns the first failure as (chunk index,
    /// error); `done` counts chunks fully played.
    fn pipeline(&self, chunks: &[String], done: &AtomicUsize) -> Option<(usize, SezitError)> {
        std::thread::scope(|scope| {
            let (tx, rx) = sync_channel::<(usize, Result<Option<Vec<f32>>>)>(2);
            let renderer = Renderer {
                phonemizer: &*self.phonemizer,
                styles: &*self.styles,
                synth: &*self.synth,
                voice: &self.voice,
                speed: self.speed,
            };
            scope.spawn(move || {
                for (i, c) in chunks.iter().enumerate() {
                    let r = catch_unwind(AssertUnwindSafe(|| renderer.render(c)))
                        .unwrap_or_else(|p| Err(panic_error("Kokoro synthesis crashed", p)));
                    let failed = r.is_err();
                    if tx.send((i, r)).is_err() || failed {
                        break;
                    }
                }
            });
            for (i, r) in rx.iter() {
                let outcome = match r {
                    Ok(Some(samples)) => catch_unwind(AssertUnwindSafe(|| {
                        self.player.play(&samples, audio::SAMPLE_RATE)
                    }))
                    .unwrap_or_else(|p| Err(panic_error("Audio playback crashed", p))),
                    Ok(None) => Ok(()),
                    Err(e) => Err(e),
                };
                if let Err(e) = outcome {
                    return Some((i, e)); // rx drops here; the worker stops
                }
                done.store(i + 1, Ordering::SeqCst);
            }
            None
        })
    }
}

impl Engine for KokoroEngine {
    /// Renders chunk N+1 on a worker thread while chunk N plays. On any
    /// failure, including a panic, the failing chunk and everything after it
    /// goes to `say`; chunks already played are not repeated.
    fn speak(&self, chunks: &[String]) -> Result<()> {
        let done = AtomicUsize::new(0);
        let failure = match catch_unwind(AssertUnwindSafe(|| self.pipeline(chunks, &done))) {
            Ok(None) => return Ok(()),
            Ok(Some(f)) => f,
            Err(p) => (
                done.load(Ordering::SeqCst),
                panic_error("Kokoro engine crashed", p),
            ),
        };
        let (i, e) = failure;
        self.note(&format!(
            "kokoro failed on chunk {} of {}, speaking the rest with say: {e}",
            i + 1,
            chunks.len()
        ));
        self.fallback.speak(&chunks[i.min(chunks.len())..])
    }

    fn name(&self) -> &'static str {
        "kokoro"
    }
}

fn say_engine(cfg: &Config) -> SayEngine {
    SayEngine::new(cfg.voice.clone(), cfg.speed.wpm())
}

/// The engine the config asks for, or `say` (with the reason logged) when
/// Kokoro is selected but not usable. Never fails.
pub fn select_engine(cfg: &Config, paths: &Paths) -> Box<dyn Engine> {
    select_engine_with(cfg, paths, &phonemize::find_espeak)
}

/// `select_engine` with an injectable espeak-ng lookup.
pub fn select_engine_with(
    cfg: &Config,
    paths: &Paths,
    find_espeak: &dyn Fn() -> Option<PathBuf>,
) -> Box<dyn Engine> {
    if cfg.engine != EngineKind::Kokoro {
        return Box::new(say_engine(cfg));
    }
    if !models::is_installed(paths) {
        log(
            paths,
            &format!(
                "kokoro selected but the model is not installed in {}; using say (run `sezit kokoro install`)",
                paths.models_dir.display()
            ),
        );
        return Box::new(say_engine(cfg));
    }
    let Some(espeak) = find_espeak() else {
        log(
            paths,
            &match phonemize::espeak() {
                Espeak::Broken(bin, why) => format!(
                    "kokoro selected but {} doesn't work ({why}); using say (run `sezit doctor`)",
                    bin.display()
                ),
                _ => "kokoro selected but espeak-ng was not found; using say (run `sezit doctor`)"
                    .to_string(),
            },
        );
        return Box::new(say_engine(cfg));
    };
    let files = ModelFiles {
        model: paths.models_dir.join(models::PINNED[0].name),
        voices: paths.models_dir.join(models::PINNED[1].name),
    };
    Box::new(KokoroEngine::new(cfg, paths, &files, espeak))
}
