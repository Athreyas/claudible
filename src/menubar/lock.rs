//! Single-instance guard: an exclusive non-blocking `flock` on
//! `<state_dir>/menubar.lock`. The OS releases it when the process exits.
use crate::paths::Paths;
use crate::{ClaudibleError, Result};
use std::fs::{File, OpenOptions};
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
    Ok(try_lock(&f).then_some(InstanceLock(f)))
}

/// True if some menu-bar app currently holds the lock (does not keep it).
pub fn is_held(paths: &Paths) -> bool {
    if !paths.state_dir.join("menubar.lock").exists() {
        return false;
    }
    open(paths).is_ok_and(|f| !try_lock(&f))
}
