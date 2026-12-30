use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// All filesystem locations claudible uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// What `~` means for this run (`CLAUDIBLE_HOME`, else the real home).
    pub home: PathBuf,
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub mute_flag: PathBuf,
    pub models_dir: PathBuf,
    pub state_dir: PathBuf,
    pub log_file: PathBuf,
    pub last_reply: PathBuf,
    pub claude_dir: PathBuf,
    pub claude_settings: PathBuf,
    pub launch_agents: PathBuf,
}

/// An env value, treating the empty string as unset.
fn non_empty(v: Option<OsString>) -> Option<PathBuf> {
    v.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Pick the home directory: `CLAUDIBLE_HOME`, else `HOME`, else `/`.
/// Empty values count as unset.
pub fn resolve_home(claudible_home: Option<OsString>, home: Option<OsString>) -> PathBuf {
    non_empty(claudible_home)
        .or_else(|| non_empty(home))
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Home for claudible paths: `CLAUDIBLE_HOME`, else `HOME`.
pub fn home_dir() -> PathBuf {
    resolve_home(std::env::var_os("CLAUDIBLE_HOME"), std::env::var_os("HOME"))
}

impl Paths {
    /// Resolve from the environment. `CLAUDIBLE_HOME` replaces `~` for claudible
    /// paths; `CLAUDE_HOME`, else Claude Code's own `CLAUDE_CONFIG_DIR`,
    /// replaces `~/.claude`. Empty values count as unset.
    pub fn from_env() -> Paths {
        let home = home_dir();
        let claude_dir = non_empty(std::env::var_os("CLAUDE_HOME"))
            .or_else(|| non_empty(std::env::var_os("CLAUDE_CONFIG_DIR")))
            .unwrap_or_else(|| home.join(".claude"));
        Self::build(&home, claude_dir)
    }

    /// Test constructor: the spec layout under `root`.
    pub fn under(root: &Path) -> Paths {
        Self::build(root, root.join(".claude"))
    }

    fn build(home: &Path, claude_dir: PathBuf) -> Paths {
        let config_dir = home.join(".config").join("claudible");
        let state_dir = home.join(".local").join("state").join("claudible");
        Paths {
            home: home.to_path_buf(),
            config_file: config_dir.join("config.toml"),
            mute_flag: config_dir.join("muted"),
            models_dir: home
                .join(".local")
                .join("share")
                .join("claudible")
                .join("models"),
            log_file: state_dir.join("claudible.log"),
            last_reply: state_dir.join("last.txt"),
            claude_settings: claude_dir.join("settings.json"),
            launch_agents: home.join("Library").join("LaunchAgents"),
            config_dir,
            state_dir,
            claude_dir,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_env_values_count_as_unset() {
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(resolve_home(os(""), os("/h")), PathBuf::from("/h"));
        assert_eq!(resolve_home(os("/c"), os("/h")), PathBuf::from("/c"));
        assert_eq!(resolve_home(None, os("")), PathBuf::from("/"));
        assert_eq!(resolve_home(os(""), None), PathBuf::from("/"));
    }

    #[test]
    fn under_records_its_home() {
        let p = Paths::under(Path::new("/x"));
        assert_eq!(p.home, PathBuf::from("/x"));
    }
}
