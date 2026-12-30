//! `sezit upgrade`: find a newer release on crates.io, install it the
//! same way this copy was installed, and restart the menu-bar app so the new
//! version is the one running. The menu-bar app also uses the version check on
//! its own, unless `check_updates` is off.
use crate::paths::Paths;
use crate::{Result, SezitError};
use semver::Version;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CRATE_URL: &str = "https://crates.io/api/v1/crates/sezit";

/// How this binary was installed, judged from its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// `cargo install`: the binary is in this cargo `bin` directory.
    Cargo(PathBuf),
    Homebrew,
    /// Inside a Mac app.
    App,
    /// Built by hand or copied somewhere else.
    Other,
}

pub fn install_kind(exe: &Path, cargo_home: &Path) -> InstallKind {
    if exe.components().any(|c| c.as_os_str() == "Cellar") {
        return InstallKind::Homebrew;
    }
    if crate::bundle::app_of(exe).is_some() {
        return InstallKind::App;
    }
    let bin = cargo_home.join("bin");
    if exe.parent() == Some(bin.as_path()) {
        return InstallKind::Cargo(cargo_home.to_path_buf());
    }
    InstallKind::Other
}

/// How a copy gets a new version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renewal {
    /// It upgrades itself.
    Itself,
    /// From the download page.
    Download,
    /// What the person has to do.
    ByHand(&'static str),
}

impl InstallKind {
    /// `download`: the new version has a Mac app to download (`has_download`).
    pub fn renewal(&self, download: bool) -> Renewal {
        match self {
            InstallKind::Cargo(_) => Renewal::Itself,
            InstallKind::App if download => Renewal::Download,
            InstallKind::App => Renewal::ByHand("In the folder you built it from, run `git pull`, then `packaging/app.sh --install`."),
            InstallKind::Homebrew => Renewal::ByHand("Run `brew upgrade sezit` in Terminal."),
            InstallKind::Other => Renewal::ByHand("Install it the way this copy was installed."),
        }
    }
}

/// Where the app is downloaded from.
pub const DOWNLOADS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");

/// Whether `version` has a Mac app to download. Not every release does: it
/// takes Apple's certificate to make one that opens on another Mac. Asks GitHub,
/// so only the Mac app does this, once there is a newer version.
pub fn has_download(version: &Version) -> bool {
    exists_at(&format!(
        concat!(
            env!("CARGO_PKG_REPOSITORY"),
            "/releases/download/v{v}/Sezit-{v}.dmg"
        ),
        v = version
    ))
}

/// Whether there is something at `url`. If it can't be asked, there isn't.
pub fn exists_at(url: &str) -> bool {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build()
        .head(url)
        .call()
        .is_ok()
}

/// How the running program was installed.
pub fn this_install() -> InstallKind {
    install_kind(crate::bundle::this_program(), &cargo_home())
}

/// `CARGO_HOME`, else `~/.cargo` (the real home: cargo ignores SEZIT_HOME).
pub fn cargo_home() -> PathBuf {
    let home = std::env::var_os("CARGO_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cargo")
        });
    // Compared with the program's own path, which has its links resolved too.
    home.canonicalize().unwrap_or(home)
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

fn net_err(e: impl std::fmt::Display) -> SezitError {
    let why = e.to_string();
    let fix = if crate::models::is_cert_error(&why) {
        "Your network presented a certificate this Mac does not trust (common on work networks). Upgrade with cargo directly, which uses the macOS keychain: cargo install sezit --version <new version> --locked (see https://crates.io/crates/sezit)"
    } else {
        "Check your network connection (HTTPS_PROXY is honoured) and try again"
    };
    SezitError::new("Can't check crates.io for a newer sezit", why, fix)
}

/// Ask crates.io for the latest versions.
pub fn fetch_versions() -> Result<(Option<String>, Option<String>)> {
    versions_at(CRATE_URL)
}

/// `fetch_versions` from another address, for tests.
pub fn versions_at(url: &str) -> Result<(Option<String>, Option<String>)> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let body = agent
        .get(url)
        // crates.io asks automated clients to identify themselves.
        .set(
            "User-Agent",
            concat!(
                "sezit/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/Athreyas/sezit)"
            ),
        )
        .call();
    let body = match body {
        // Nothing is published under this name yet, so nothing is newer.
        Err(ureq::Error::Status(404, _)) => return Ok((None, None)),
        reply => reply.map_err(net_err)?,
    };
    let body = body.into_string().map_err(net_err)?;
    parse_versions(&body).ok_or_else(|| net_err("unexpected reply from crates.io"))
}

/// The cargo command that installs `version`.
pub fn cargo_args(version: &Version) -> Vec<String> {
    vec![
        "install".into(),
        "sezit".into(),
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
            SezitError::new(
                "Can't run cargo",
                format!("{}: {e}", cargo.display()),
                "Install Rust from https://rustup.rs, or run the cargo command shown above yourself",
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(SezitError::new(
            format!("cargo could not install sezit {version}"),
            format!("cargo exited with {status}"),
            "Read cargo's message above. An old Rust is the usual cause: run `rustup update`, then `sezit upgrade` again",
        ))
    }
}

/// Process ids of the running menu-bar app: the one the lock file names, else
/// (an app older than 0.1.0) whatever runs as `sezit menubar`.
fn menubar_pids(paths: &Paths) -> Vec<u32> {
    if let Some(pid) = crate::menubar::lock::holder(paths) {
        return vec![pid];
    }
    let Some(mut sys) = sysinfo::System::new().ok() else {
        return Vec::new();
    };
    // Command lines are only read when asked for.
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_cmd(sysinfo::UpdateKind::Always),
    );
    let me = std::process::id();
    // The folder is named after the program, also for Claudible's.
    let name = paths.state_dir.file_name().unwrap_or_default();
    sys.processes()
        .iter()
        .filter(|(pid, p)| pid.as_u32() != me && is_menubar_command(p.cmd(), name))
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

fn is_menubar_command(cmd: &[std::ffi::OsString], name: &std::ffi::OsStr) -> bool {
    cmd.first()
        .is_some_and(|a| Path::new(a).file_name().is_some_and(|n| n == name))
        && cmd.get(1).is_some_and(|a| a == "menubar")
}

/// Stop the running menu-bar app, if any, and wait for it to be gone.
/// Returns false only if one is still running.
pub fn stop_menubar(paths: &Paths) -> bool {
    use crate::menubar::lock::is_held;
    if !is_held(paths) {
        return true;
    }
    for pid in menubar_pids(paths) {
        // SAFETY: plain signal to a pid just identified as our menu-bar app.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_held(paths) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// What `restart_menubar` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    NotRunning,
    Restarted,
    /// The old app is still running, or the new one did not start.
    Failed,
}

/// Restart a running menu-bar app so it runs the new binary.
pub fn restart_menubar(paths: &Paths, bin: &Path) -> Restart {
    if !crate::menubar::lock::is_held(paths) {
        return Restart::NotRunning;
    }
    if stop_menubar(paths) && start_menubar(paths, bin) {
        Restart::Restarted
    } else {
        Restart::Failed
    }
}

/// Start the menu-bar app in the background. False if it did not come up.
pub fn start_menubar(paths: &Paths, bin: &Path) -> bool {
    let mut cmd = Command::new(bin);
    cmd.arg("menubar")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    own_session(&mut cmd);
    if cmd.spawn().is_err() {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while !crate::menubar::lock::is_held(paths) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Give the child its own session: closing this terminal does not end it, and
/// neither does launchd when it cleans up after the app that started it.
pub fn own_session(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid is async-signal-safe and touches no shared state.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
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
        let json =
            r#"{"crate":{"name":"sezit","max_version":"0.1.0-rc.2","max_stable_version":null}}"#;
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
            install_kind(Path::new("/Users/a/.cargo/bin/sezit"), home),
            InstallKind::Cargo(home.to_path_buf())
        );
        assert_eq!(
            install_kind(
                Path::new("/opt/homebrew/Cellar/sezit/0.1.0/bin/sezit"),
                home
            ),
            InstallKind::Homebrew
        );
        assert_eq!(
            install_kind(Path::new("/Users/a/src/sezit/target/release/sezit"), home),
            InstallKind::Other
        );
        assert_eq!(
            install_kind(Path::new("/Applications/X.app/Contents/MacOS/sezit"), home),
            InstallKind::App
        );
    }

    #[test]
    fn recognises_the_menubar_command() {
        let is = |a: &[&str], name: &str| {
            let cmd: Vec<_> = a.iter().map(Into::into).collect();
            is_menubar_command(&cmd, name.as_ref())
        };
        assert!(is(&["/Users/a/.cargo/bin/sezit", "menubar"], "sezit"));
        assert!(is(&["/x/claudible", "menubar"], "claudible"));
        assert!(!is(&["/x/claudible", "menubar"], "sezit"));
        assert!(!is(&["sezit", "speak"], "sezit"));
        assert!(!is(&["vim", "menubar"], "sezit"));
        assert!(!is(&[], "sezit"));
    }

    #[test]
    fn nothing_to_restart_when_no_app_runs() {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::under(d.path());
        assert!(stop_menubar(&p));
        assert_eq!(
            restart_menubar(&p, Path::new("/nonexistent")),
            Restart::NotRunning
        );
    }

    #[test]
    fn certificate_errors_point_to_cargo() {
        let e = net_err("Connection Failed: tls connection init failed: invalid peer certificate: UnknownIssuer");
        assert!(e.fix.contains("cargo install sezit --version"), "{}", e.fix);
    }

    #[test]
    fn cargo_command_pins_version_and_lockfile() {
        assert_eq!(
            cargo_args(&v("0.1.0-rc.2")).join(" "),
            "install sezit --version 0.1.0-rc.2 --locked"
        );
    }
}
