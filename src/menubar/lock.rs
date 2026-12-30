//! Single-instance guard: an exclusive non-blocking `flock` on
//! `<state_dir>/menubar.lock`. The OS releases it when the process exits. The
//! file names its holder, so an upgrade or uninstall can stop that app.
use crate::paths::Paths;
use crate::speech::{process_start_time, PidRecord};
use crate::{ClaudibleError, Result};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;

/// Holds the lock until dropped.
#[derive(Debug)]
pub struct InstanceLock(#[allow(dead_code)] File);

fn open(paths: &Paths) -> Result<File> {
    let fail = |e: std::io::Error| {
        ClaudibleError::new(
            "Can't create the menu-bar lock file",
            format!("{}: {e}", paths.state_dir.join("menubar.lock").display()),
            "Check that the state folder is writable",
        )
    };
    crate::fsutil::create_private_dir(&paths.state_dir)?;
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(paths.state_dir.join("menubar.lock"))
        .map_err(fail)
}

fn try_lock(f: &File) -> bool {
    // SAFETY: flock on an fd we own for the duration of the call.
    unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

/// `Some(lock)` if we are the only menu-bar app, `None` if another holds it.
pub fn acquire(paths: &Paths) -> Result<Option<InstanceLock>> {
    let f = open(paths)?;
    // `is_held` takes the lock for an instant, so one refusal proves nothing.
    for _ in 0..5 {
        if try_lock(&f) {
            record_holder(&f);
            return Ok(Some(InstanceLock(f)));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(None)
}

/// Write our pid into the lock file. Best effort: without it the app is still
/// found by its command line.
fn record_holder(mut f: &File) {
    let pid = std::process::id();
    let Some(started) = process_start_time(pid) else {
        return;
    };
    if let Ok(text) = serde_json::to_string(&PidRecord { pid, started }) {
        let _ = f.set_len(0).and_then(|()| f.write_all(text.as_bytes()));
    }
}

/// The running menu-bar app's pid, if the lock file names a live one.
/// Versions before 0.1.0 left the file empty.
pub fn holder(paths: &Paths) -> Option<u32> {
    let text = std::fs::read_to_string(paths.state_dir.join("menubar.lock")).ok()?;
    let rec: PidRecord = serde_json::from_str(&text).ok()?;
    (rec.pid > 1 && process_start_time(rec.pid) == Some(rec.started)).then_some(rec.pid)
}

/// True if some menu-bar app currently holds the lock (does not keep it).
pub fn is_held(paths: &Paths) -> bool {
    if !paths.state_dir.join("menubar.lock").exists() {
        return false;
    }
    open(paths).is_ok_and(|f| !try_lock(&f))
}
