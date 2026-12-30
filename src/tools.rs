//! Where the outside programs sezit runs come from. Never whatever `PATH`
//! happens to name first: hooks run in the folder and environment of the
//! project Claude Code is working on.
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Where Homebrew lives on Apple Silicon and Intel Macs.
const BREW_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
/// Where MacPorts and Nix put programs.
const OTHER_DIRS: [&str; 3] = [
    "/opt/local/bin",
    "/run/current-system/sw/bin",
    "/nix/var/nix/profiles/default/bin",
];
/// The same under someone's own home folder.
const HOME_DIRS: [&str; 3] = ["homebrew/bin", ".homebrew/bin", ".nix-profile/bin"];

/// A program that is part of macOS, by its full path. Tests put stand-ins in
/// the folder named by `SEZIT_TEST_TOOLS`.
pub fn system(path: &str) -> PathBuf {
    let path = Path::new(path);
    std::env::var_os("SEZIT_TEST_TOOLS")
        .and_then(|dir| Some(Path::new(&dir).join(path.file_name()?)))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| path.to_path_buf())
}

/// A program from Homebrew: its own folders first, then `PATH`.
pub fn homebrew(name: &str) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SEZIT_TEST_TOOLS") {
        return Some(Path::new(&dir).join(name)).filter(|p| p.is_file());
    }
    find_in(
        name,
        &BREW_DIRS.map(Path::new),
        std::env::var_os("PATH").as_deref(),
    )
}

/// Every copy of a program that package managers install, best first. Looks
/// beyond `PATH`, because an app opened from Finder has only the system's.
pub fn everywhere(name: &str) -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("SEZIT_TEST_TOOLS") {
        return Some(Path::new(&dir).join(name))
            .filter(|p| p.is_file())
            .into_iter()
            .collect();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = Vec::new();
    for bin in BREW_DIRS {
        dirs.push(bin.into());
        // Installed, but not linked where programs are looked for.
        if let Some(prefix) = Path::new(bin).parent() {
            dirs.push(prefix.join("opt").join(name).join("bin"));
        }
    }
    dirs.extend(OTHER_DIRS.map(PathBuf::from));
    if let Some(home) = home.filter(|h| h.is_absolute()) {
        dirs.extend(HOME_DIRS.map(|d| home.join(d)));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for p in dirs
        .iter()
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
    {
        if p.is_file() && !found.contains(&p) {
            found.push(p);
        }
    }
    found
}

/// Relative `PATH` entries are skipped: they mean "the current project".
pub fn find_in(name: &str, first: &[&Path], path_var: Option<&OsStr>) -> Option<PathBuf> {
    let from_path = path_var
        .map(|p| std::env::split_paths(p).collect::<Vec<_>>())
        .unwrap_or_default();
    first
        .iter()
        .copied()
        .chain(from_path.iter().map(PathBuf::as_path))
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_win_and_relative_ones_are_skipped() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("brew"), "").unwrap();
        assert_eq!(
            find_in("brew", &[&a], Some(b.as_os_str())),
            Some(b.join("brew"))
        );
        std::fs::write(a.join("brew"), "").unwrap();
        assert_eq!(
            find_in("brew", &[&a], Some(b.as_os_str())),
            Some(a.join("brew"))
        );
        assert_eq!(find_in("brew", &[], None), None);
        // Cargo.toml is in the current folder of this test.
        for path in [".", "", ":"] {
            assert_eq!(find_in("Cargo.toml", &[], Some(OsStr::new(path))), None);
        }
    }

    #[test]
    fn system_programs_have_full_paths() {
        assert_eq!(system("/usr/bin/say"), Path::new("/usr/bin/say"));
    }
}
