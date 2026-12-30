//! espeak-ng, the one outside program Kokoro needs, installed through
//! Homebrew with the user's consent.
use crate::engine::kokoro::phonemize::{self, espeak, find_espeak, Espeak};
use crate::{Result, SezitError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What to type to get an espeak-ng that works.
pub fn espeak_command() -> String {
    let verb = find_brew().as_deref().map_or("install", brew_verb);
    format!("brew {verb} espeak-ng")
}

/// `brew` in the standard Homebrew folders, then on `PATH`.
pub fn find_brew() -> Option<PathBuf> {
    crate::tools::homebrew("brew")
}

/// Whether there is an espeak-ng that works.
pub fn espeak_installed() -> bool {
    find_espeak().is_some()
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
        Some("The natural voices need espeak-ng, which is missing or doesn't work, so the Mac's own voice is used. `sezit doctor` can put that right.")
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

/// `install`, or `reinstall` when Homebrew already has it: then the copy it has
/// is broken, and `install` would leave it as it is.
pub fn brew_verb(brew: &Path) -> &'static str {
    let has = brew.parent().and_then(Path::parent).is_some_and(|prefix| {
        std::fs::symlink_metadata(prefix.join("opt/espeak-ng")).is_ok()
            || prefix.join("Cellar/espeak-ng").is_dir()
    });
    if has {
        "reinstall"
    } else {
        "install"
    }
}

/// Have Homebrew install or repair espeak-ng, and check that it then works.
/// With `log`, its output is appended there (menu bar); without, it is shown
/// in the terminal (setup).
pub fn install_espeak(brew: &Path, log: Option<&Path>) -> Result<()> {
    let verb = brew_verb(brew);
    let mut cmd = Command::new(brew);
    cmd.args([verb, "espeak-ng"])
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        // Not asked for here, and it can take minutes on a full Mac.
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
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
            format!("Run `brew {verb} espeak-ng` yourself"),
        )
    })?;
    let fix = format!("Run `brew {verb} espeak-ng` in a terminal to see why");
    if !status.success() {
        return Err(SezitError::new(
            "Homebrew could not install espeak-ng",
            format!("brew exited with {status}"),
            fix,
        ));
    }
    // Just after a copy is replaced, macOS can stop the new one from running for
    // a moment.
    let mut found = Espeak::Missing;
    for wait in [0, 1, 2, 3, 4, 5, 5, 5, 5] {
        std::thread::sleep(std::time::Duration::from_secs(wait));
        phonemize::ask_again();
        found = espeak();
        if matches!(found, Espeak::Ready(_)) {
            break;
        }
    }
    match found {
        Espeak::Ready(_) => Ok(()),
        Espeak::Broken(bin, why) => Err(SezitError::new(
            "espeak-ng is installed but doesn't work",
            format!("{}: {why}", bin.display()),
            fix,
        )),
        Espeak::Missing => Err(SezitError::new(
            "espeak-ng can't be found after installing it",
            format!("{} said it was done", brew.display()),
            fix,
        )),
    }
}
