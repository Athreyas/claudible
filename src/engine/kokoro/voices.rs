//! Voice style vectors from `voices-v1.0.bin`: an npz (zip of STORE entries)
//! of `<voice>.npy`, each float32 `[510, 1, 256]`.
use crate::models::ModelFiles;
use crate::{ClaudibleError, Result};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;

/// Width of one style row.
pub const STYLE_DIM: usize = 256;

/// Where the engine gets a style row from.
pub trait Styles: Send + Sync {
    fn style_for(&self, voice: &str, n_tokens: usize) -> Result<Vec<f32>>;
}

fn err(why: impl Into<String>) -> ClaudibleError {
    ClaudibleError::new(
        "Can't read the Kokoro voices file",
        why,
        "Re-run `claudible kokoro install` to download it again",
    )
}

/// Voice names in the voices file, sorted. Empty when unreadable.
pub fn list_voices(files: &ModelFiles) -> Vec<String> {
    let Ok(f) = std::fs::File::open(&files.voices) else {
        return Vec::new();
    };
    let Ok(z) = zip::ZipArchive::new(f) else {
        return Vec::new();
    };
    let mut names: Vec<String> = z
        .file_names()
        .filter_map(|n| n.strip_suffix(".npy").map(str::to_string))
        .collect();
    names.sort();
    names
}

/// Reads rows lazily and keeps the last voice loaded.
pub struct VoiceFile {
    path: PathBuf,
    cache: Mutex<Option<(String, Vec<f32>)>>,
}

impl VoiceFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            cache: Mutex::new(None),
        }
    }

    fn load(&self, voice: &str) -> Result<Vec<f32>> {
        let f = std::fs::File::open(&self.path).map_err(|e| err(e.to_string()))?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| err(e.to_string()))?;
        let mut entry = z
            .by_name(&format!("{voice}.npy"))
            .map_err(|_| err(format!("there is no voice named '{voice}'")))?;
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| err(e.to_string()))?;
        parse_npy_f32(&buf)
    }
}

/// Little-endian float32 payload of a version 1.0 `.npy`.
fn parse_npy_f32(buf: &[u8]) -> Result<Vec<f32>> {
    if buf.len() < 10 || &buf[..6] != b"\x93NUMPY" || buf[6] != 1 {
        return Err(err("a voice entry is not a version 1 .npy array"));
    }
    let hl = u16::from_le_bytes([buf[8], buf[9]]) as usize;
    let header = buf
        .get(10..10 + hl)
        .ok_or_else(|| err("truncated .npy header"))?;
    if !String::from_utf8_lossy(header).contains("<f4") {
        return Err(err("a voice array is not little-endian float32"));
    }
    let data = &buf[10 + hl..];
    if data.is_empty() || !data.len().is_multiple_of(STYLE_DIM * 4) {
        return Err(err("a voice array has an unexpected size"));
    }
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect())
}

impl Styles for VoiceFile {
    /// Row `n_tokens - 1` (the model picks style by sequence length), clamped
    /// to the last row.
    fn style_for(&self, voice: &str, n_tokens: usize) -> Result<Vec<f32>> {
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        if cache.as_ref().is_none_or(|(v, _)| v != voice) {
            *cache = Some((voice.to_string(), self.load(voice)?));
        }
        let data = &cache
            .as_ref()
            .map(|(_, d)| d)
            .ok_or_else(|| err("no data"))?;
        let rows = data.len() / STYLE_DIM;
        let row = n_tokens.saturating_sub(1).min(rows - 1);
        Ok(data[row * STYLE_DIM..(row + 1) * STYLE_DIM].to_vec())
    }
}
