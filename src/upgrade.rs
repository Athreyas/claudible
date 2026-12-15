//! `claudible upgrade`: find a newer release on crates.io, install it the
//! same way this copy was installed, and restart the menu-bar app so the new
//! version is the one running. The only network use besides the Kokoro
//! download, and only when asked for.
use crate::paths::Paths;
use crate::{ClaudibleError, Result};
use semver::Version;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CRATE_URL: &str = "https://crates.io/api/v1/crates/claudible";

/// How this binary was installed, judged from its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// `cargo install`: the binary is in this cargo `bin` directory.
    Cargo(PathBuf),
    Homebrew,
    /// Built by hand or copied somewhere else.
    Other,
}

pub fn install_kind(exe: &Path, cargo_home: &Path) -> InstallKind {
    if exe.components().any(|c| c.as_os_str() == "Cellar") {
        return InstallKind::Homebrew;
    }
    let bin = cargo_home.join("bin");
    if exe.parent() == Some(bin.as_path()) {
        return InstallKind::Cargo(cargo_home.to_path_buf());
    }
    InstallKind::Other
}

/// `CARGO_HOME`, else `~/.cargo` (the real home: cargo ignores CLAUDIBLE_HOME).
pub fn cargo_home() -> PathBuf {
    std::env::var_os("CARGO_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cargo")
        })
}

/// The newest version worth offering. A release candidate follows newer
/// pre-releases too; a stable version only follows stable releases.
pub fn newer_version(
    current: &Version,
    max: Option<&str>,
    max_stable: Option<&str>,
) -> Option<Version> {
    let pick = if current.pre.is_empty() {
        max_stable
    } else {
        max.or(max_stable)
    };
    let v = Version::parse(pick?).ok()?;
    (v > *current).then_some(v)
}

/// `(max_version, max_stable_version)` from the crates.io crate JSON.
pub fn parse_versions(json: &str) -> Option<(Option<String>, Option<String>)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let c = v.get("crate")?;
    let s = |k: &str| c.get(k).and_then(|x| x.as_str()).map(str::to_string);
    Some((s("max_version"), s("max_stable_version")))
}

fn net_err(e: impl std::fmt::Display) -> ClaudibleError {
    let why = e.to_string();
    let fix = if crate::models::is_cert_error(&why) {
        "Your network presented a certificate this Mac does not trust (common on work networks). Upgrade with cargo directly, which uses the macOS keychain: cargo install claudible --version <new version> --locked (see https://crates.io/crates/claudible)"
    } else {
        "Check your network connection (HTTPS_PROXY is honoured) and try again"
    };
    ClaudibleError::new("Can't check crates.io for a newer claudible", why, fix)
}

/// Ask crates.io for the latest versions.
pub fn fetch_versions() -> Result<(Option<String>, Option<String>)> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let body = agent
        .get(CRATE_URL)
        // crates.io asks automated clients to identify themselves.
        .set(
            "User-Agent",
            concat!(
                "claudible/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/Athreyas/claudible)"
            ),
        )
        .call()
        .map_err(net_err)?
        .into_string()
        .map_err(net_err)?;
    parse_versions(&body).ok_or_else(|| net_err("unexpected reply from crates.io"))
}

/// The cargo command that installs `version`.
pub fn cargo_args(version: &Version) -> Vec<String> {
    vec![
        "install".into(),
        "claudible".into(),
        "--version".into(),
        version.to_string(),
        "--locked".into(),
    ]
}

fn find_cargo(cargo_home: &Path) -> PathBuf {
    let own = cargo_home.join("bin").join("cargo");
    if own.is_file() {
        own
    } else {
        PathBuf::from("cargo")
    }
}

/// Run `cargo install` for `version`, with its output shown to the user.
pub fn cargo_install(cargo_home: &Path, version: &Version) -> Result<()> {
    let cargo = find_cargo(cargo_home);
    let status = Command::new(&cargo)
        .args(cargo_args(version))
        .status()
        .map_err(|e| {
            ClaudibleError::new(
                "Can't run cargo",
                format!("{}: {e}", cargo.display()),
                "Install Rust from https://rustup.rs, or run the cargo command shown above yourself",
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(ClaudibleError::new(
            format!("cargo could not install claudible {version}"),
            format!("cargo exited with {status}"),
            "Read cargo's message above. An old Rust is the usual cause: run `rustup update`, then `claudible upgrade` again",
        ))
    }
}

/// Process ids of other running `claudible menubar` processes.
fn menubar_pids() -> Vec<u32> {
    let Some(mut sys) = sysinfo::System::new().ok() else {
        return Vec::new();
    };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let me = std::process::id();
    sys.processes()
        .iter()
        .filter(|(pid, p)| {
            pid.as_u32() != me
                && p.cmd()
                    .first()
                    .is_some_and(|a| Path::new(a).file_name().is_some_and(|n| n == "claudible"))
                && p.cmd().get(1).is_some_and(|a| a == "menubar")
        })
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

/// Restart a running menu-bar app so it runs the new binary. Returns true if
/// one was restarted. Nothing happens when none is running.
pub fn restart_menubar(paths: &Paths, bin: &Path) -> bool {
    if !crate::menubar::lock::is_held(paths) {
        return false;
    }
    for pid in menubar_pids() {
        // SAFETY: plain signal to a pid we just found by name and arguments.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while crate::menubar::lock::is_held(paths) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut cmd = Command::new(bin);
    cmd.arg("menubar")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Its own session, so closing this terminal does not end it.
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn rc_follows_newer_prereleases_and_finals() {
        let cur = v("0.1.0-rc.1");
        assert_eq!(
            newer_version(&cur, Some("0.1.0-rc.2"), None),
            Some(v("0.1.0-rc.2"))
        );
        assert_eq!(
            newer_version(&cur, Some("0.1.0"), Some("0.1.0")),
            Some(v("0.1.0"))
        );
        assert_eq!(newer_version(&cur, Some("0.1.0-rc.1"), None), None);
        assert_eq!(newer_version(&cur, None, None), None);
    }

    #[test]
    fn stable_ignores_prereleases() {
        let cur = v("0.1.0");
        assert_eq!(newer_version(&cur, Some("0.2.0-rc.1"), Some("0.1.0")), None);
        assert_eq!(
            newer_version(&cur, Some("0.2.0-rc.1"), Some("0.1.1")),
            Some(v("0.1.1"))
        );
    }

    #[test]
    fn never_offers_a_downgrade_or_garbage() {
        let cur = v("0.1.0-rc.2");
        assert_eq!(newer_version(&cur, Some("0.1.0-rc.1"), None), None);
        assert_eq!(newer_version(&cur, Some("not-a-version"), None), None);
    }

    #[test]
    fn parses_crates_io_reply() {
        let json = r#"{"crate":{"name":"claudible","max_version":"0.1.0-rc.2","max_stable_version":null}}"#;
        assert_eq!(
            parse_versions(json),
            Some((Some("0.1.0-rc.2".into()), None))
        );
        assert_eq!(parse_versions("{}"), None);
        assert_eq!(parse_versions("<html>"), None);
    }

    #[test]
    fn detects_install_kind() {
        let home = Path::new("/Users/a/.cargo");
        assert_eq!(
            install_kind(Path::new("/Users/a/.cargo/bin/claudible"), home),
            InstallKind::Cargo(home.to_path_buf())
        );
        assert_eq!(
            install_kind(
                Path::new("/opt/homebrew/Cellar/claudible/0.1.0/bin/claudible"),
                home
            ),
            InstallKind::Homebrew
        );
        assert_eq!(
            install_kind(
                Path::new("/Users/a/src/claudible/target/release/claudible"),
                home
            ),
            InstallKind::Other
        );
    }

    #[test]
    fn certificate_errors_point_to_cargo() {
        let e = net_err("Connection Failed: tls connection init failed: invalid peer certificate: UnknownIssuer");
        assert!(
            e.fix.contains("cargo install claudible --version"),
            "{}",
            e.fix
        );
    }

    #[test]
    fn cargo_command_pins_version_and_lockfile() {
        assert_eq!(
            cargo_args(&v("0.1.0-rc.2")).join(" "),
            "install claudible --version 0.1.0-rc.2 --locked"
        );
    }
}
