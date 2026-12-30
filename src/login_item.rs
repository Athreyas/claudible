use crate::{Result, SezitError};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const LABEL: &str = "com.sezit.menubar";

/// The launchd operations, abstracted so tests never run the real launchctl.
pub trait LaunchCtl {
    fn bootstrap(&self, plist: &Path) -> Result<()>;
    fn bootout(&self, label: &str) -> Result<()>;
}

/// Real launchctl for the current user's GUI domain.
pub struct RealLaunchCtl;

fn domain() -> String {
    // SAFETY: getuid has no preconditions and cannot fail.
    format!("gui/{}", unsafe { libc::getuid() })
}

impl LaunchCtl for RealLaunchCtl {
    fn bootstrap(&self, plist: &Path) -> Result<()> {
        let out = Command::new("/bin/launchctl")
            .arg("bootstrap")
            .arg(domain())
            .arg(plist)
            .output()
            .map_err(|e| {
                SezitError::new(
                    "Can't run launchctl",
                    e.to_string(),
                    "Make sure /bin/launchctl exists (macOS only)",
                )
            })?;
        if out.status.success() {
            return Ok(());
        }
        Err(SezitError::new(
            "Can't start the menu-bar app at login",
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
            "Log out and in again, or run `sezit setup` once more",
        ))
    }

    fn bootout(&self, label: &str) -> Result<()> {
        // A non-zero exit here almost always means "not loaded", which is fine.
        let _ = Command::new("/bin/launchctl")
            .arg("bootout")
            .arg(format!("{}/{label}", domain()))
            .output();
        Ok(())
    }
}

/// Where the agent called `label` is described.
pub fn plist_path(dir: &Path, label: &str) -> PathBuf {
    dir.join(format!("{label}.plist"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist_text(bin: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>Label</key>\n\t<string>{LABEL}</string>\n\
\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t\t<string>menubar</string>\n\t</array>\n\
\t<key>RunAtLoad</key>\n\t<true/>\n\
\t<key>KeepAlive</key>\n\t<false/>\n\
\t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
</dict>\n\
</plist>\n",
        xml_escape(&bin.to_string_lossy())
    )
}

fn io_err(what: &str, path: &Path, e: std::io::Error) -> SezitError {
    SezitError::new(
        what,
        format!("{}: {e}", path.display()),
        "Check that ~/Library/LaunchAgents exists and is writable",
    )
}

/// Write the agent plist atomically, so the app starts at the next login.
/// The menu-bar app uses this on its own: launchd must not be told anything,
/// because the job it would stop is the app itself.
pub fn add(plist_dir: &Path, bin: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(plist_dir)
        .map_err(|e| io_err("Can't create the LaunchAgents folder", plist_dir, e))?;
    let path = plist_path(plist_dir, LABEL);
    crate::fsutil::write_atomic(&path, plist_text(bin).as_bytes(), 0o644)
        .map_err(|e| io_err("Can't write the login item", &path, e))?;
    Ok(path)
}

/// `add`, then (re)load it, which starts the app now. Safe to repeat.
pub fn enable(plist_dir: &Path, bin: &Path, ctl: &dyn LaunchCtl) -> Result<()> {
    let path = add(plist_dir, bin)?;
    ctl.bootout(LABEL)?;
    ctl.bootstrap(&path)
}

/// `remove`, then unload it, which stops an app launchd started.
pub fn disable(plist_dir: &Path, ctl: &dyn LaunchCtl) -> Result<()> {
    remove(plist_dir)?;
    ctl.bootout(LABEL)
}

/// Remove the agent plist; a running app keeps running. Missing is fine.
pub fn remove(plist_dir: &Path) -> Result<()> {
    remove_label(plist_dir, LABEL).map(|_| ())
}

/// `remove` for any label. False if there was none.
pub fn remove_label(plist_dir: &Path, label: &str) -> Result<bool> {
    let path = plist_path(plist_dir, label);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_err("Can't remove the login item", &path, e)),
    }
}

pub fn is_enabled(plist_dir: &Path) -> bool {
    plist_path(plist_dir, LABEL).exists()
}
