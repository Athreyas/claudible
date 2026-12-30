//! espeak-ng, the one outside program Kokoro needs, installed through
//! Homebrew with the user's consent.
use crate::{ClaudibleError, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `brew` in the standard Homebrew folders, then on `PATH`.
pub fn find_brew() -> Option<PathBuf> {
    crate::tools::homebrew("brew")
}

pub fn espeak_installed() -> bool {
    crate::engine::kokoro::phonemize::find_espeak().is_some()
}

pub fn no_brew() -> ClaudibleError {
    ClaudibleError::new(
        "Can't install espeak-ng",
        "Homebrew is not installed",
        "Install Homebrew from https://brew.sh, then run `brew install espeak-ng`",
    )
}

/// Run `brew install espeak-ng`. With `log`, its output is appended there
/// (menu bar); without, it is shown in the terminal (setup).
pub fn install_espeak(brew: &Path, log: Option<&Path>) -> Result<()> {
    let mut cmd = Command::new(brew);
    cmd.args(["install", "espeak-ng"])
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        .stdin(Stdio::null());
    if let Some(log) = log {
        let open = || crate::log::open(log);
        if let (Ok(out), Ok(err)) = (open(), open()) {
            cmd.stdout(out).stderr(err);
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    let status = cmd.status().map_err(|e| {
        ClaudibleError::new(
            "Can't run Homebrew",
            format!("{}: {e}", brew.display()),
            "Run `brew install espeak-ng` yourself",
        )
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(ClaudibleError::new(
            "Homebrew could not install espeak-ng",
            format!("brew exited with {status}"),
            "Run `brew install espeak-ng` in a terminal to see why",
        ))
    }
}
