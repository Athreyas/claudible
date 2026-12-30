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

/// Whether the app is somewhere it won't stay. macOS runs a download that was
/// never moved from a hidden, random folder, and a disk image goes away: hooks
/// that point there would stop working.
pub fn is_temporary(app: &Path) -> bool {
    app.starts_with("/Volumes")
        || app
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_app_around_the_program() {
        let app = |p: &str| app_of(Path::new(p)).map(|a| a.display().to_string());
        assert_eq!(
            app("/Applications/X.app/Contents/MacOS/claudible").as_deref(),
            Some("/Applications/X.app")
        );
        assert_eq!(app("/Users/me/.cargo/bin/claudible"), None);
        assert_eq!(app("/tmp/x/Contents/MacOS/claudible"), None);
        assert_eq!(app("claudible"), None);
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
