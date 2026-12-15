use crate::paths::Paths;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

/// Append one line to the log file (created 0600 in a 0700 directory).
/// Best-effort: never panics, never errors.
pub fn log(paths: &Paths, msg: &str) {
    let _ = crate::fsutil::create_private_dir(&paths.state_dir);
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
