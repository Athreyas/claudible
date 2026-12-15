//! Voice lists for the menu. Cached so polling never re-runs `say` or re-reads
//! the Kokoro voices file unless the engine or model state changes.
use crate::config::EngineKind;
use crate::engine::kokoro::voices::list_voices;
use crate::models::{self, ModelFiles};
use crate::paths::Paths;
use std::process::Command;

pub const SYSTEM_DEFAULT: &str = "System default";

/// English voice names from the output of `say -v ?`, in order, deduplicated.
/// Lines look like `Eddy (English (US))  en_US    # Hello!`; odd lines are skipped.
pub fn parse_say_voices(out: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in out.lines() {
        let Some((left, _sample)) = line.split_once('#') else {
            continue;
        };
        let left = left.trim_end();
        let Some(split) = left.rfind(char::is_whitespace) else {
            continue;
        };
        let (name, locale) = (left[..split].trim(), left[split..].trim());
        let is_english = locale
            .strip_prefix("en")
            .is_some_and(|rest| rest.starts_with('_') || rest.starts_with('-'));
        if name.is_empty() || !is_english || names.iter().any(|n| n == name) {
            continue;
        }
        names.push(name.to_string());
    }
    names
}

/// English voices installed on this Mac, or empty if `say` can't be run.
pub fn system_voices() -> Vec<String> {
    let out = Command::new("/usr/bin/say").args(["-v", "?"]).output();
    match out {
        Ok(o) if o.status.success() => parse_say_voices(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// Remembers the voice list for the last (engine, model installed) pair.
#[derive(Default)]
pub struct VoiceCache {
    key: Option<(EngineKind, bool)>,
    voices: Vec<String>,
}

impl VoiceCache {
    pub fn get(&mut self, paths: &Paths, engine: EngineKind, installed: bool) -> Vec<String> {
        if self.key != Some((engine, installed)) {
            self.voices = match engine {
                EngineKind::Say => {
                    let mut v = vec![SYSTEM_DEFAULT.to_string()];
                    v.extend(system_voices());
                    v
                }
                EngineKind::Kokoro if installed => list_voices(&ModelFiles {
                    model: paths.models_dir.join(models::PINNED[0].name),
                    voices: paths.models_dir.join(models::PINNED[1].name),
                }),
                EngineKind::Kokoro => Vec::new(),
            };
            self.key = Some((engine, installed));
        }
        self.voices.clone()
    }
}
