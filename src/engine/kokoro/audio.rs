//! 16-bit PCM WAV writing and `afplay` playback.
use super::proc::wait_deadline;
use super::Player;
use crate::{ClaudibleError, Result};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

/// Kokoro's output rate.
pub const SAMPLE_RATE: u32 = 24_000;

fn audio_err(what: &str, why: impl ToString) -> ClaudibleError {
    ClaudibleError::new(
        what,
        why.to_string(),
        "Check free disk space and that /usr/bin/afplay exists",
    )
}

/// Create a new file readable by us only. Fails if the path already exists
/// (nothing is ever overwritten or followed through a planted link).
pub fn create_private_new(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// Write mono 16-bit PCM to an already open file.
pub fn write_wav_to(file: std::fs::File, samples: &[f32], sample_rate: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let fail = |e: hound::Error| audio_err("Can't write the audio file", e);
    let mut w = hound::WavWriter::new(std::io::BufWriter::new(file), spec).map_err(fail)?;
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32768.0)
            .round()
            .clamp(-32768.0, 32767.0);
        w.write_sample(v as i16).map_err(fail)?;
    }
    w.finalize().map_err(fail)
}

/// Write mono 16-bit PCM to a new private file at `path`.
pub fn write_wav(path: &Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    let file = create_private_new(path).map_err(|e| audio_err("Can't create the audio file", e))?;
    write_wav_to(file, samples, sample_rate)
}

/// Plays through `afplay` as a child in our own process group, so `stop`
/// (SIGTERM to the group) silences it too.
pub struct AfplayPlayer {
    dir: PathBuf,
    program: String,
    grace: Duration,
    namer: Box<dyn Fn() -> String + Send + Sync>,
}

/// Playback may overrun the audio length by this much before we give up.
const DEFAULT_GRACE: Duration = Duration::from_secs(10);

/// Unpredictable file name: process-randomly keyed hash of time, pid, counter.
fn random_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    h.write_u128(nanos);
    h.write_u32(std::process::id());
    h.write_u32(SEQ.fetch_add(1, Ordering::Relaxed));
    format!("{PREFIX}{:016x}.wav", h.finish())
}

const PREFIX: &str = "kokoro-";
const STALE: Duration = Duration::from_secs(600);

impl AfplayPlayer {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_program(
            dir,
            crate::tools::system("/usr/bin/afplay")
                .to_string_lossy()
                .into(),
        )
    }

    pub fn with_program(dir: PathBuf, program: String) -> Self {
        Self {
            dir,
            program,
            grace: DEFAULT_GRACE,
            namer: Box::new(random_name),
        }
    }

    pub fn with_grace(mut self, grace: Duration) -> Self {
        self.grace = grace;
        self
    }

    /// Replace the temp-file name source (tests).
    pub fn with_namer(mut self, namer: Box<dyn Fn() -> String + Send + Sync>) -> Self {
        self.namer = namer;
        self
    }

    /// Create the private temp file, retrying with a new name on a clash.
    fn create_file(&self) -> Result<(PathBuf, std::fs::File)> {
        let mut last = None;
        for _ in 0..8 {
            let path = self.dir.join((self.namer)());
            match create_private_new(&path) {
                Ok(f) => return Ok((path, f)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(audio_err("Can't create the audio file", e)),
            }
        }
        Err(audio_err(
            "Can't create the audio file",
            last.map_or("name clash".into(), |e| e.to_string()),
        ))
    }

    /// A SIGTERM'd speaker cannot clean up after itself; drop old leftovers.
    fn remove_stale(&self) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with(PREFIX) && name.ends_with(".wav")) {
                continue;
            }
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age > STALE);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Player for AfplayPlayer {
    fn play(&self, samples: &[f32], sample_rate: u32) -> Result<()> {
        // Only a directory we create gets mode 0700; existing ones are left alone.
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)
            .map_err(|e| audio_err("Can't create the audio folder", e))?;
        self.remove_stale();
        let (path, file) = self.create_file()?;
        let _cleanup = Cleanup(path.clone());
        write_wav_to(file, samples, sample_rate)?;
        let secs = samples.len() as f64 / f64::from(sample_rate.max(1));
        let limit = Duration::from_secs_f64(secs) + self.grace;
        let mut child = Command::new(&self.program)
            .arg(&path)
            .spawn()
            .map_err(|e| audio_err("Can't run afplay", e))?;
        match wait_deadline(&mut child, limit) {
            Ok(Some(status)) if status.success() => Ok(()),
            Ok(Some(status)) => Err(audio_err(
                "afplay failed",
                format!("it exited with {status}"),
            )),
            Ok(None) => Err(audio_err(
                "afplay did not finish",
                format!("it timed out after {limit:?}"),
            )),
            Err(e) => Err(audio_err("Can't wait for afplay", e)),
        }
    }
}

/// Drop leading and trailing near-silence (below -60 dB of the peak), keeping
/// a short margin, like `kokoro_onnx.trim`.
pub fn trim_silence(samples: &[f32]) -> &[f32] {
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
    if peak <= 0.0 {
        return samples;
    }
    let thr = peak * 0.001;
    let first = samples.iter().position(|s| s.abs() > thr);
    let last = samples.iter().rposition(|s| s.abs() > thr);
    match (first, last) {
        (Some(a), Some(b)) => {
            let margin = (SAMPLE_RATE / 100) as usize; // 10 ms
            &samples[a.saturating_sub(margin)..(b + 1 + margin).min(samples.len())]
        }
        _ => samples,
    }
}
