//! espeak-ng, the one outside program Kokoro needs, installed through
//! Homebrew with the user's consent.
use crate::{ClaudibleError, Result};
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where Homebrew lives on Apple Silicon and Intel Macs.
const BREW_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// `brew` on `PATH`, then in the standard Homebrew folders (the menu-bar app
/// started at login has a minimal `PATH`).
pub fn find_brew() -> Option<PathBuf> {
    find_brew_in(
        std::env::var_os("PATH").as_deref(),
        &BREW_DIRS.map(Path::new),
    )
}

pub fn find_brew_in(path_var: Option<&OsStr>, extra: &[&Path]) -> Option<PathBuf> {
    path_var
        .map(|p| std::env::split_paths(p).collect::<Vec<_>>())
        .unwrap_or_default()
        .iter()
        .map(PathBuf::as_path)
        .chain(extra.iter().copied())
        .map(|d| d.join("brew"))
        .find(|p| p.is_file())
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
        let open = || OpenOptions::new().create(true).append(true).open(log);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_brew_on_path_then_extra_dirs() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("brew"), "").unwrap();
        assert_eq!(
            find_brew_in(Some(a.as_os_str()), &[&b]),
            Some(b.join("brew"))
        );
        assert_eq!(find_brew_in(None, &[&a]), None);
        std::fs::write(a.join("brew"), "").unwrap();
        assert_eq!(
            find_brew_in(Some(a.as_os_str()), &[&b]),
            Some(a.join("brew"))
        );
    }
}
