//! espeak-ng, the one outside program Kokoro needs, installed through
//! Homebrew with the user's consent.
use crate::{Result, SezitError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `brew` in the standard Homebrew folders, then on `PATH`.
pub fn find_brew() -> Option<PathBuf> {
    crate::tools::homebrew("brew")
}

pub fn espeak_installed() -> bool {
    crate::engine::kokoro::phonemize::find_espeak().is_some()
}

/// What the chosen natural voice still needs, for someone at a terminal.
/// Without it, replies are read in the Mac's own voice.
pub fn natural_voice_needs(
    cfg: &crate::config::Config,
    paths: &crate::paths::Paths,
) -> Option<&'static str> {
    if cfg.engine != crate::config::EngineKind::Kokoro {
        None
    } else if !espeak_installed() {
        Some("The natural voices need espeak-ng, which isn't on this Mac, so the Mac's own voice is used. Install it with: brew install espeak-ng")
    } else if !crate::models::is_installed(paths) {
        Some("The natural voices aren't downloaded yet, so the Mac's own voice is used. Get them with: sezit kokoro install")
    } else {
        None
    }
}

pub fn no_brew() -> SezitError {
    SezitError::new(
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
        SezitError::new(
            "Can't run Homebrew",
            format!("{}: {e}", brew.display()),
            "Run `brew install espeak-ng` yourself",
        )
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(SezitError::new(
            "Homebrew could not install espeak-ng",
            format!("brew exited with {status}"),
            "Run `brew install espeak-ng` in a terminal to see why",
        ))
    }
}
