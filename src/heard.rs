//! What became of the last reply Claude Code handed over. The hook runs
//! unseen, so this is how the app and `sezit doctor` can tell why it is quiet.

use crate::fsutil::{create_private_dir, write_atomic};
use crate::paths::Paths;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Read aloud, at least from its start.
    Read,
    /// Read in the Mac's own voice, since the natural one that was chosen
    /// couldn't be used.
    StoodIn,
    Muted,
    /// Nothing in it to read, such as a reply that is only code.
    Nothing,
    /// Why it could not be read.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    /// Seconds since 1970.
    pub at: u64,
    pub outcome: Outcome,
}

fn file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("heard.json")
}

/// Best effort: a reply is read whether or not this can be written down.
pub fn record(paths: &Paths, outcome: Outcome) {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Ok(text) = serde_json::to_string(&Heard { at, outcome }) {
        let _ = create_private_dir(&paths.state_dir);
        let _ = write_atomic(&file(paths), text.as_bytes(), 0o600);
    }
}

/// The last reply, or `None` if none has come since the last `forget`.
pub fn last(paths: &Paths) -> Option<Heard> {
    serde_json::from_str(&std::fs::read_to_string(file(paths)).ok()?).ok()
}

/// Start over, as after connecting: what came before says nothing about now.
pub fn forget(paths: &Paths) {
    let _ = std::fs::remove_file(file(paths));
}
