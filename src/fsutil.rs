//! Private-by-default file helpers: atomic writes with the mode set at
//! creation, and 0700 directories.

use crate::{ClaudibleError, Result};
use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Atomically replace `path` with `bytes`. The file is created with `mode`
/// (never wider, even briefly), fsynced, then renamed over `path`; the temp
/// file lives in the same directory under a name unique to this call.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp_name = format!(
        ".{name}.tmp{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let tmp = match dir {
        Some(d) => d.join(tmp_name),
        None => PathBuf::from(tmp_name),
    };
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)?;
        // The umask may only have removed bits at creation; set the exact mode.
        f.set_permissions(Permissions::from_mode(mode))?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Create `dir` (and missing parents); a directory we create is 0700, an
/// existing one is left alone.
pub fn create_private_dir(dir: &Path) -> Result<()> {
    let fail = |what: String, e: std::io::Error| {
        ClaudibleError::new(what, e.to_string(), "Check the folder's permissions")
    };
    if dir.is_dir() {
        return Ok(());
    }
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| fail(format!("Can't create {}", parent.display()), e))?;
    }
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && dir.is_dir() => Ok(()),
        Err(e) => Err(fail(format!("Can't create {}", dir.display()), e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn mode_is_set_at_creation_and_replaces_content() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.txt");
        write_atomic(&f, b"one", 0o600).unwrap();
        assert_eq!(mode(&f), 0o600);
        write_atomic(&f, b"two", 0o600).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        let g = d.path().join("b.txt");
        write_atomic(&g, b"x", 0o644).unwrap();
        assert_eq!(mode(&g), 0o644);
    }

    #[test]
    fn no_temp_left_after_success_or_failure() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.txt");
        write_atomic(&f, b"ok", 0o600).unwrap();
        // Rename onto a non-empty directory fails after the temp was written.
        let blocked = d.path().join("blocked");
        std::fs::create_dir_all(blocked.join("inner")).unwrap();
        assert!(write_atomic(&blocked, b"x", 0o600).is_err());
        // A missing parent fails before anything exists.
        assert!(write_atomic(&d.path().join("nope/x"), b"x", 0o600).is_err());
        let mut names: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["a.txt", "blocked"]);
    }

    #[test]
    fn concurrent_writers_never_collide_or_tear() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("c.txt");
        std::thread::scope(|sc| {
            for t in 0..8 {
                let f = &f;
                sc.spawn(move || {
                    for i in 0..50 {
                        let body = format!("{t}-{i}\n").repeat(200);
                        write_atomic(f, body.as_bytes(), 0o600).unwrap();
                    }
                });
            }
        });
        let text = std::fs::read_to_string(&f).unwrap();
        let first = text.lines().next().unwrap();
        assert!(text.lines().all(|l| l == first), "torn write");
        let n = std::fs::read_dir(d.path()).unwrap().count();
        assert_eq!(n, 1, "leftover temp files");
    }

    #[test]
    fn private_dir_is_0700_but_existing_dirs_are_untouched() {
        let d = tempfile::tempdir().unwrap();
        let new = d.path().join("a/b");
        create_private_dir(&new).unwrap();
        assert_eq!(mode(&new), 0o700);
        let old = d.path().join("old");
        std::fs::create_dir(&old).unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
        create_private_dir(&old).unwrap();
        assert_eq!(mode(&old), 0o755);
    }
}
