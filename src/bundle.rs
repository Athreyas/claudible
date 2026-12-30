//! The program as a Mac app: the same binary inside a `.app` folder.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// This program's own path, the one that hooks and the login item should name.
pub fn this_program() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let exe = std::env::current_exe().unwrap_or_default();
        crate::setup::stable_bin_path(&exe.canonicalize().unwrap_or(exe))
    })
}

/// The `.app` folder that `exe` belongs to, if it is a Mac app.
pub fn app_of(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let app = macos.parent()?.parent()?;
    (macos.ends_with("Contents/MacOS") && app.extension().is_some_and(|e| e == "app"))
        .then_some(app)
}

/// A program that the Mac app carries.
pub fn helper(name: &str) -> Option<PathBuf> {
    let path = app_of(this_program())?.join("Contents/Helpers").join(name);
    path.is_file().then_some(path)
}

/// The folder of data that a program carried by the app needs.
pub fn helper_data(helper: &Path) -> Option<PathBuf> {
    let contents = helper.parent()?.parent()?;
    let dir = contents
        .join("Resources")
        .join(format!("{}-data", helper.file_name()?.to_str()?));
    (contents.ends_with("Contents") && dir.is_dir()).then_some(dir)
}

/// Whether the app is somewhere it won't stay. macOS runs a download that was
/// never moved from a hidden, random folder, and a disk image goes away: hooks
/// that point there would stop working.
pub fn is_temporary(app: &Path) -> bool {
    app.starts_with("/Volumes")
        || app
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
}

/// An app opened from Finder doesn't get what the person's shell sets up. If
/// they keep Claude Code's settings in a folder of their own, connecting would
/// change a file that Claude Code never reads. So ask their shell, as editors
/// do. Call this first thing, while the program has one thread.
pub fn adopt_claude_dir() {
    const VAR: &str = "CLAUDE_CONFIG_DIR";
    let set = |v: &str| std::env::var_os(v).is_some_and(|v| !v.is_empty());
    if app_of(this_program()).is_none() || set(VAR) || set("CLAUDE_HOME") {
        return;
    }
    let shell = std::env::var_os("SHELL").map_or("/bin/zsh".into(), PathBuf::from);
    if let Some(dir) = ask_shell(&shell, VAR).filter(|d| Path::new(d).is_absolute()) {
        std::env::set_var(VAR, dir);
    }
}

/// What `var` is in a terminal. `None` if it is unset, or the shell is slow.
fn ask_shell(shell: &Path, var: &str) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    if !shell.is_absolute() {
        return None;
    }
    // Startup files may print things of their own around the answer.
    let (open, close) = ("[sezit<", ">sezit]");
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c"])
        .arg(format!("printf '%s' \"{open}${var}{close}\""))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = out.read_to_end(&mut text);
        let _ = tx.send(text);
    });
    let text = rx.recv_timeout(std::time::Duration::from_secs(3)).ok();
    let _ = child.kill();
    let _ = child.wait();
    let text = String::from_utf8(text?).ok()?;
    let value = text.rsplit_once(open)?.1.split_once(close)?.0;
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_is_asked_for_what_it_sets() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let shell = d.path().join("shell");
        let answer = |script: &str| {
            std::fs::write(&shell, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&shell, PermissionsExt::from_mode(0o755)).unwrap();
            ask_shell(&shell, "A_VAR")
        };
        let run = "[ \"$1 $2 $3\" = '-l -i -c' ] && sh -c \"$4\"; echo Bye";
        assert_eq!(
            answer(&format!("echo Welcome; export A_VAR='/a b/c'; {run}")).as_deref(),
            Some("/a b/c")
        );
        assert_eq!(answer(&format!("unset A_VAR; {run}")), None);
        assert_eq!(answer("exec sleep 30"), None);
        assert_eq!(ask_shell(Path::new("zsh"), "HOME"), None);
    }

    #[test]
    fn finds_the_app_around_the_program() {
        let app = |p: &str| app_of(Path::new(p)).map(|a| a.display().to_string());
        assert_eq!(
            app("/Applications/X.app/Contents/MacOS/sezit").as_deref(),
            Some("/Applications/X.app")
        );
        assert_eq!(app("/Users/me/.cargo/bin/sezit"), None);
        assert_eq!(app("/tmp/x/Contents/MacOS/sezit"), None);
        assert_eq!(app("sezit"), None);
    }

    #[test]
    fn finds_a_helpers_data_only_inside_an_app() {
        let d = tempfile::tempdir().unwrap();
        let contents = d.path().join("X.app/Contents");
        let data = contents.join("Resources/espeak-ng-data");
        let helper = contents.join("Helpers/espeak-ng");
        assert_eq!(helper_data(&helper), None);
        std::fs::create_dir_all(&data).unwrap();
        assert_eq!(helper_data(&helper), Some(data));
        assert_eq!(helper_data(Path::new("/opt/homebrew/bin/espeak-ng")), None);
    }

    #[test]
    fn knows_the_places_an_app_does_not_stay() {
        let t = |p: &str| is_temporary(Path::new(p));
        assert!(t("/private/var/folders/a/b/T/AppTranslocation/C-D/d/X.app"));
        assert!(t("/Volumes/X/X.app"));
        assert!(!t("/Applications/X.app"));
        assert!(!t("/Users/me/Applications/X.app"));
    }
}
