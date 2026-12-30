//! espeak-ng, the helper that the natural voices need, as the settings window
//! tells people about it: where it came from, and how its last install went.

use crate::engine::kokoro::phonemize::{espeak, Espeak};
use crate::fsutil::{create_private_dir, write_atomic};
use crate::models::ModelInstaller;
use crate::paths::Paths;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Who put it on this Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The Mac app carries it.
    App,
    /// Homebrew, with its version.
    Homebrew(Option<String>),
    MacPorts,
    /// Some other way: where it is.
    Elsewhere(PathBuf),
}

impl Source {
    pub fn of(bin: &Path) -> Source {
        if crate::bundle::helper_data(bin).is_some() {
            return Source::App;
        }
        // Homebrew's own folders only hold links to
        // <prefix>/Cellar/espeak-ng/<version>/bin.
        let real = bin.canonicalize().unwrap_or_else(|_| bin.to_path_buf());
        let mut parts = real.components().map(|c| c.as_os_str());
        if parts.any(|p| p == "Cellar") {
            let version = parts.nth(1).map(|v| v.to_string_lossy().into_owned());
            return Source::Homebrew(version);
        }
        if bin.starts_with("/opt/local") {
            return Source::MacPorts;
        }
        Source::Elsewhere(bin.to_path_buf())
    }
}

/// The last install or repair that was started from here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// Seconds since 1970.
    pub at: u64,
    /// There was one already, and it didn't work.
    pub repair: bool,
    /// Why it didn't work out, if it didn't.
    pub failed: Option<String>,
}

fn file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("espeak.json")
}

pub fn last(paths: &Paths) -> Option<Last> {
    serde_json::from_str(&std::fs::read_to_string(file(paths)).ok()?).ok()
}

/// Have Homebrew install or repair espeak-ng, and write down how it went. Ask
/// the person first.
pub fn install(paths: &Paths, installer: &dyn ModelInstaller, log: Option<&Path>) -> Result<()> {
    let repair = matches!(espeak(), Espeak::Broken(..));
    let done = installer.install_espeak(log);
    let last = Last {
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        repair,
        failed: done.as_ref().err().map(|e| e.why.clone()),
    };
    // Best effort: it is installed whether or not this can be written down.
    if let Ok(text) = serde_json::to_string(&last) {
        let _ = create_private_dir(&paths.state_dir);
        let _ = write_atomic(&file(paths), text.as_bytes(), 0o600);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_installed_it() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let real = root.join("Cellar/espeak-ng/1.52.0/bin/espeak-ng");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "").unwrap();
        let link = root.join("espeak-ng");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(Source::of(&link), Source::Homebrew(Some("1.52.0".into())));
        assert_eq!(
            Source::of(Path::new("/opt/local/bin/espeak-ng")),
            Source::MacPorts
        );
        let own = Path::new("/usr/local/bin/espeak-ng-of-my-own");
        assert_eq!(Source::of(own), Source::Elsewhere(own.into()));
    }

    #[test]
    fn remembers_how_the_last_install_went() {
        struct NoBrew;
        impl ModelInstaller for NoBrew {
            fn install(&self, _: &Paths, _: &mut dyn FnMut(u64, u64)) -> Result<()> {
                Ok(())
            }
        }
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::under(d.path());
        assert_eq!(last(&paths), None);
        assert!(install(&paths, &NoBrew, None).is_err());
        let why = last(&paths).unwrap().failed.unwrap();
        assert!(why.contains("Homebrew"), "{why}");
    }
}
