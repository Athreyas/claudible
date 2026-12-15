use crate::paths::Paths;
use crate::speech::stop;
use crate::{ClaudibleError, Result};

pub fn is_muted(paths: &Paths) -> bool {
    paths.mute_flag.exists()
}

/// Mute (creates the flag, stops current speech) or unmute (removes the flag).
pub fn set_muted(paths: &Paths, muted: bool) -> Result<()> {
    if muted {
        if let Some(dir) = paths.mute_flag.parent() {
            std::fs::create_dir_all(dir).map_err(|e| io_err(paths, e))?;
        }
        std::fs::write(&paths.mute_flag, b"").map_err(|e| io_err(paths, e))?;
        stop(paths)
    } else {
        match std::fs::remove_file(&paths.mute_flag) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_err(paths, e)),
        }
    }
}

fn io_err(paths: &Paths, e: std::io::Error) -> ClaudibleError {
    ClaudibleError::new(
        "Can't change the mute setting",
        format!("{}: {e}", paths.mute_flag.display()),
        "Check that the config directory is writable",
    )
}
