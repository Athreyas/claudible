use crate::paths::Paths;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

const MAX_BYTES: u64 = 1024 * 1024;

/// Where the log goes once it is full.
pub fn old_log(paths: &Paths) -> std::path::PathBuf {
    paths.log_file.with_extension("log.1")
}

/// Append one line to the log file (created 0600 in a 0700 directory).
/// Best-effort: never panics, never errors.
pub fn log(paths: &Paths, msg: &str) {
    let _ = crate::fsutil::create_private_dir(&paths.state_dir);
    // Keep it bounded: one older file, replaced each time.
    if std::fs::metadata(&paths.log_file).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&paths.log_file, old_log(paths));
    }
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&paths.log_file)
    else {
        return;
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(f, "[{secs}] {msg}");
}
