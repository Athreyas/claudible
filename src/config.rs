use crate::error::{Result, SezitError};
use crate::paths::Paths;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const KEYS: &str = "engine, voice, speed, read_mode, summary_sentences, code_notice, \
archive_enabled, archive_dir, kokoro_voice, shortcut_stop, shortcut_repeat, shortcut_mute, check_updates";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReadMode {
    FinalAnswer,
    Everything,
    Summary,
}

impl ReadMode {
    fn as_str(self) -> &'static str {
        match self {
            ReadMode::FinalAnswer => "final-answer",
            ReadMode::Everything => "everything",
            ReadMode::Summary => "summary",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Say,
    Kokoro,
}

impl EngineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EngineKind::Say => "say",
            EngineKind::Kokoro => "kokoro",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Slow,
    Normal,
    Fast,
    Faster,
}

impl Speed {
    /// Words per minute for `say`.
    pub fn wpm(self) -> u32 {
        match self {
            Speed::Slow => 160,
            Speed::Normal => 200,
            Speed::Fast => 240,
            Speed::Faster => 280,
        }
    }

    /// Speed multiplier for Kokoro.
    pub fn kokoro(self) -> f32 {
        match self {
            Speed::Slow => 0.9,
            Speed::Normal => 1.1,
            Speed::Fast => 1.3,
            Speed::Faster => 1.5,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Speed::Slow => "slow",
            Speed::Normal => "normal",
            Speed::Fast => "fast",
            Speed::Faster => "faster",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub engine: EngineKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    pub speed: Speed,
    pub read_mode: ReadMode,
    pub summary_sentences: u8,
    pub code_notice: bool,
    pub archive_enabled: bool,
    #[serde(skip_serializing_if = "is_unset")]
    pub archive_dir: PathBuf,
    pub kokoro_voice: String,
    /// Global shortcuts (menu-bar app only): canonical text or "off".
    pub shortcut_stop: String,
    pub shortcut_repeat: String,
    pub shortcut_mute: String,
    /// The menu-bar app asks crates.io for a newer version now and then.
    pub check_updates: bool,
}

impl Default for Config {
    /// Every setting at its default, except `archive_dir`, which is left
    /// empty ("unset"): the real home must never leak in. `defaults_for` and
    /// `load` fill it from `Paths::home`.
    fn default() -> Self {
        Config {
            engine: EngineKind::Say,
            voice: None,
            speed: Speed::Normal,
            read_mode: ReadMode::FinalAnswer,
            summary_sentences: 3,
            code_notice: true,
            archive_enabled: false,
            archive_dir: PathBuf::new(),
            kokoro_voice: "af_heart".to_string(),
            shortcut_stop: crate::shortcuts::DEFAULT_STOP.to_string(),
            shortcut_repeat: crate::shortcuts::DEFAULT_REPEAT.to_string(),
            shortcut_mute: crate::shortcuts::DEFAULT_MUTE.to_string(),
            check_updates: true,
        }
    }
}

fn is_unset(p: &Path) -> bool {
    p.as_os_str().is_empty()
}

fn default_archive_dir(paths: &Paths) -> PathBuf {
    paths.home.join("Documents/sezit/transcripts")
}

/// Expand a leading `~`/`~/` and require an absolute path: the hook runs in
/// Claude's working directory, so a relative path would write transcripts
/// into the user's project.
fn absolute_dir(key: &str, value: &str, home: &Path) -> Result<PathBuf> {
    let expanded = if value == "~" {
        home.to_path_buf()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(value)
    };
    if value.is_empty() || !expanded.is_absolute() {
        return Err(SezitError::new(
            format!("Can't set config key '{key}'"),
            format!("'{value}' is not an absolute path"),
            "Use an absolute path such as /Users/you/transcripts, or one starting with ~/",
        ));
    }
    Ok(expanded)
}

fn bad_value(key: &str, value: &str, valid: &str) -> SezitError {
    SezitError::new(
        format!("Can't set config key '{key}'"),
        format!("'{value}' is not a valid value"),
        format!("Use one of: {valid}"),
    )
}

fn parse_bool(key: &str, value: &str) -> Result<bool> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(bad_value(key, value, "true|false")),
    }
}

/// The settings in `text` that can be read, each on its own.
fn keep_usable(text: &str, dropped: &mut Vec<String>) -> toml::Table {
    let mut kept = toml::Table::new();
    // Every setting is one line, so a line that can't be read costs only itself.
    let whole = text.parse::<toml::Table>();
    let entries: Vec<(String, toml::Value)> = match whole {
        Ok(t) => t.into_iter().collect(),
        Err(_) => text
            .lines()
            .filter_map(|l| match l.parse::<toml::Table>() {
                Ok(t) => Some(t),
                Err(_) => {
                    dropped.push(format!("a line that can't be read: {}", l.trim()));
                    None
                }
            })
            .flatten()
            .collect(),
    };
    for (key, value) in entries {
        let alone = toml::Table::from_iter([(key.clone(), value.clone())]);
        if toml::Value::Table(alone).try_into::<Config>().is_ok() {
            kept.insert(key, value);
        } else {
            dropped.push(format!("{key} can't be {value}"));
        }
    }
    kept
}

impl Config {
    /// The defaults, with `archive_dir` under `paths.home`.
    pub fn defaults_for(paths: &Paths) -> Config {
        Config {
            archive_dir: default_archive_dir(paths),
            ..Config::default()
        }
    }

    /// Load config; a missing file yields defaults, unknown keys are ignored.
    /// An unset (or relative, hand-edited) `archive_dir` becomes the default
    /// under `paths.home`, so nothing ever resolves the real home.
    pub fn load(paths: &Paths) -> Result<Config> {
        let text = match std::fs::read_to_string(&paths.config_file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Config::defaults_for(paths))
            }
            Err(e) => {
                return Err(SezitError::new(
                    format!("Can't read {}", paths.config_file.display()),
                    e.to_string(),
                    "Check the file's permissions, or delete it to restore defaults",
                ))
            }
        };
        let mut cfg: Config = toml::from_str(&text).map_err(|e| {
            SezitError::new(
                format!("Can't parse {}", paths.config_file.display()),
                e.to_string().trim().to_string(),
                format!(
                    "Fix that line by hand, or delete the file to restore the defaults (keys: {KEYS})"
                ),
            )
        })?;
        if is_unset(&cfg.archive_dir) {
            cfg.archive_dir = default_archive_dir(paths);
        } else if !cfg.archive_dir.is_absolute() {
            crate::log::log(
                paths,
                &format!(
                    "ignoring relative archive_dir '{}' in {}; using the default (set an absolute path with `sezit config set archive_dir /path`)",
                    cfg.archive_dir.display(),
                    paths.config_file.display()
                ),
            );
            cfg.archive_dir = default_archive_dir(paths);
        }
        Ok(cfg)
    }

    /// Put right what an older version or an edit by hand left in the settings
    /// file: values that can't be used go back to their defaults, one by one,
    /// and the rest stays. Returns what was changed, for telling the person.
    pub fn repair(paths: &Paths) -> Result<Vec<String>> {
        let mut changed = Vec::new();
        let mut cfg = match Config::load(paths) {
            Ok(cfg) => cfg,
            Err(broken) => {
                let text = std::fs::read_to_string(&paths.config_file).map_err(|_| broken)?;
                let kept = keep_usable(&text, &mut changed);
                let mut cfg: Config = toml::Value::Table(kept).try_into().unwrap_or_default();
                if !cfg.archive_dir.is_absolute() {
                    cfg.archive_dir = default_archive_dir(paths);
                }
                // The one thing here that can't be worked out again.
                let copy = paths.config_file.with_extension("toml.broken");
                let _ = crate::fsutil::write_atomic(&copy, text.as_bytes(), 0o600);
                cfg
            }
        };
        if let Some(v) = &cfg.voice {
            if !crate::menubar::voices::say_voice_exists(v) {
                changed.push(format!("the system voice \"{v}\" is not on this Mac"));
                cfg.voice = None;
            }
        }
        let natural = crate::menubar::voices::kokoro_voices(paths, true);
        if !natural.is_empty() && !natural.contains(&cfg.kokoro_voice) {
            changed.push(format!(
                "there is no natural voice \"{}\"",
                cfg.kokoro_voice
            ));
            cfg.kokoro_voice = Config::default().kokoro_voice;
        }
        if !changed.is_empty() {
            cfg.save(paths)?;
        }
        Ok(changed)
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        let io_err = |what: String, e: std::io::Error| {
            SezitError::new(
                what,
                e.to_string(),
                "Check that the directory exists and is writable",
            )
        };
        crate::fsutil::create_private_dir(&paths.config_dir)?;
        let text = toml::to_string_pretty(self).map_err(|e| {
            SezitError::new(
                "Can't serialise config",
                e.to_string(),
                "Report this as a bug",
            )
        })?;
        // Atomic write: readers (the hooks) never see a half-written config,
        // and concurrent saves never share a temp path.
        crate::fsutil::write_atomic(&paths.config_file, text.as_bytes(), 0o600)
            .map_err(|e| io_err(format!("Can't write {}", paths.config_file.display()), e))
    }

    /// String value of a key, or `None` for an unknown key. Unset voice is "none".
    pub fn get(&self, key: &str) -> Option<String> {
        Some(match key {
            "engine" => self.engine.as_str().to_string(),
            "voice" => self.voice.clone().unwrap_or_else(|| "none".to_string()),
            "speed" => self.speed.as_str().to_string(),
            "read_mode" => self.read_mode.as_str().to_string(),
            "summary_sentences" => self.summary_sentences.to_string(),
            "code_notice" => self.code_notice.to_string(),
            "archive_enabled" => self.archive_enabled.to_string(),
            "archive_dir" => self.archive_dir.display().to_string(),
            "kokoro_voice" => self.kokoro_voice.clone(),
            "shortcut_stop" => self.shortcut_stop.clone(),
            "shortcut_repeat" => self.shortcut_repeat.clone(),
            "shortcut_mute" => self.shortcut_mute.clone(),
            "check_updates" => self.check_updates.to_string(),
            _ => return None,
        })
    }

    /// `home` is what a leading `~` in `archive_dir` expands to.
    pub fn set(&mut self, key: &str, value: &str, home: &Path) -> Result<()> {
        match key {
            "engine" => {
                self.engine = match value {
                    "say" => EngineKind::Say,
                    "kokoro" => EngineKind::Kokoro,
                    _ => return Err(bad_value(key, value, "say|kokoro")),
                }
            }
            "voice" => {
                self.voice = match value {
                    "" | "none" => None,
                    // The name `sezit voices` lists for it.
                    v if v.eq_ignore_ascii_case(crate::menubar::voices::SYSTEM_DEFAULT) => None,
                    v => Some(v.to_string()),
                }
            }
            "speed" => {
                self.speed = match value {
                    "slow" => Speed::Slow,
                    "normal" => Speed::Normal,
                    "fast" => Speed::Fast,
                    "faster" => Speed::Faster,
                    _ => return Err(bad_value(key, value, "slow|normal|fast|faster")),
                }
            }
            "read_mode" => {
                self.read_mode = match value {
                    "final-answer" => ReadMode::FinalAnswer,
                    "everything" => ReadMode::Everything,
                    "summary" => ReadMode::Summary,
                    _ => return Err(bad_value(key, value, "final-answer|everything|summary")),
                }
            }
            "summary_sentences" => {
                self.summary_sentences = value
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| bad_value(key, value, "a whole number from 1 to 255"))?
            }
            "code_notice" => self.code_notice = parse_bool(key, value)?,
            "archive_enabled" => self.archive_enabled = parse_bool(key, value)?,
            "check_updates" => self.check_updates = parse_bool(key, value)?,
            "archive_dir" => {
                self.archive_dir = absolute_dir(key, value, home)?;
            }
            "kokoro_voice" => {
                if value.is_empty() {
                    return Err(bad_value(
                        key,
                        value,
                        "a Kokoro voice name such as af_heart",
                    ));
                }
                self.kokoro_voice = value.to_string();
            }
            "shortcut_stop" | "shortcut_repeat" | "shortcut_mute" => {
                let v = crate::shortcuts::parse(value)?
                    .unwrap_or_else(|| crate::shortcuts::OFF.to_string());
                let taken = [
                    ("shortcut_stop", &self.shortcut_stop),
                    ("shortcut_repeat", &self.shortcut_repeat),
                    ("shortcut_mute", &self.shortcut_mute),
                ]
                .into_iter()
                .find(|(k, cur)| *k != key && v != crate::shortcuts::OFF && **cur == v);
                if let Some((other, _)) = taken {
                    return Err(SezitError::new(
                        format!("Can't use {v} for {key}"),
                        format!("{other} already uses it"),
                        format!(
                            "Pick another shortcut, or first run `sezit config set {other} off`"
                        ),
                    ));
                }
                match key {
                    "shortcut_stop" => self.shortcut_stop = v,
                    "shortcut_repeat" => self.shortcut_repeat = v,
                    _ => self.shortcut_mute = v,
                }
            }
            _ => {
                return Err(SezitError::new(
                    format!("Can't set config key '{key}'"),
                    "it is not a known key",
                    format!("Valid keys: {KEYS}"),
                ))
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use std::path::Path;

    fn h() -> &'static Path {
        Path::new("/h")
    }

    #[test]
    fn defaults_match_spec() {
        let c = Config::defaults_for(&Paths::under(Path::new("/h")));
        assert_eq!(c.engine, EngineKind::Say);
        assert_eq!(c.voice, None);
        assert_eq!(c.speed, Speed::Normal);
        assert_eq!(c.read_mode, ReadMode::FinalAnswer);
        assert_eq!(c.summary_sentences, 3);
        assert!(c.code_notice);
        assert!(!c.archive_enabled);
        assert_eq!(c.archive_dir, Path::new("/h/Documents/sezit/transcripts"));
        assert_eq!(c.kokoro_voice, "af_heart");
        assert_eq!(
            [Speed::Slow, Speed::Normal, Speed::Fast, Speed::Faster].map(|s| s.wpm()),
            [160, 200, 240, 280]
        );
        assert_eq!(
            [Speed::Slow, Speed::Normal, Speed::Fast, Speed::Faster].map(|s| s.kokoro()),
            [0.9, 1.1, 1.3, 1.5]
        );
    }

    #[test]
    fn config_roundtrip_via_toml() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        assert_eq!(Config::load(&paths).unwrap().engine, EngineKind::Say);
        let mut c = Config::default();
        c.set("engine", "kokoro", h()).unwrap();
        c.set("voice", "Samantha", h()).unwrap();
        c.set("speed", "fast", h()).unwrap();
        c.set("read_mode", "summary", h()).unwrap();
        c.set("summary_sentences", "5", h()).unwrap();
        c.set("code_notice", "false", h()).unwrap();
        c.set("archive_enabled", "true", h()).unwrap();
        c.set("archive_dir", "/tmp/x", &paths.home).unwrap();
        c.set("kokoro_voice", "am_adam", h()).unwrap();
        c.save(&paths).unwrap();
        let back = Config::load(&paths).unwrap();
        assert_eq!(back, c);
        assert_eq!(back.get("read_mode").as_deref(), Some("summary"));
        assert_eq!(back.get("voice").as_deref(), Some("Samantha"));
        assert_eq!(back.get("nope"), None);
    }

    #[test]
    fn unknown_file_keys_ignored_and_partial_file_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(&paths.config_file, "speed = \"slow\"\nfuture = 1\n").unwrap();
        let c = Config::load(&paths).unwrap();
        assert_eq!(c.speed, Speed::Slow);
        assert_eq!(c.engine, EngineKind::Say);
    }

    #[test]
    fn set_unknown_key_errors_with_fix_text() {
        let mut c = Config::default();
        let e = c.set("bogus", "1", h()).unwrap_err();
        assert!(!e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty());
        assert!(e.fix.contains("engine") && e.fix.contains("kokoro_voice"));
        let e = c.set("speed", "warp", h()).unwrap_err();
        assert!(!e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty());
        assert!(e.fix.contains("slow|normal|fast|faster"));
        assert_eq!(c.speed, Speed::Normal);
    }

    #[test]
    fn partial_file_resolves_archive_dir_under_paths_home() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(&paths.config_file, "speed = \"slow\"\n").unwrap();
        let c = Config::load(&paths).unwrap();
        assert_eq!(
            c.archive_dir,
            dir.path().join("Documents/sezit/transcripts")
        );
        // A missing file resolves the same way.
        let d2 = tempfile::tempdir().unwrap();
        let c = Config::load(&Paths::under(d2.path())).unwrap();
        assert_eq!(c.archive_dir, d2.path().join("Documents/sezit/transcripts"));
    }

    #[test]
    fn set_archive_dir_expands_tilde_and_requires_absolute() {
        let mut c = Config::defaults_for(&Paths::under(Path::new("/h")));
        c.set("archive_dir", "~/notes/out", h()).unwrap();
        assert_eq!(c.archive_dir, Path::new("/h/notes/out"));
        c.set("archive_dir", "~", h()).unwrap();
        assert_eq!(c.archive_dir, Path::new("/h"));
        c.set("archive_dir", "/abs/dir", h()).unwrap();
        assert_eq!(c.archive_dir, Path::new("/abs/dir"));
        for bad in ["relative/dir", "./x", "~bob/x", "x"] {
            let e = c.set("archive_dir", bad, h()).unwrap_err();
            assert!(!e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty());
            assert!(e.fix.contains("absolute"), "{}", e.fix);
            assert_eq!(c.archive_dir, Path::new("/abs/dir"), "{bad} changed it");
        }
    }

    #[test]
    fn load_ignores_a_relative_archive_dir_from_a_hand_edited_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(&paths.config_file, "archive_dir = \"transcripts\"\n").unwrap();
        let c = Config::load(&paths).unwrap();
        assert_eq!(
            c.archive_dir,
            dir.path().join("Documents/sezit/transcripts")
        );
        let log = std::fs::read_to_string(&paths.log_file).unwrap();
        assert!(log.contains("archive_dir"), "{log}");
    }

    #[test]
    fn parse_error_fix_names_the_real_command() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(&paths.config_file, "speed = [").unwrap();
        let e = Config::load(&paths).unwrap_err();
        assert!(e.fix.contains("restore the defaults"), "{}", e.fix);
    }

    #[test]
    fn invalid_toml_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(&paths.config_file, "speed = [").unwrap();
        let e = Config::load(&paths).unwrap_err();
        assert!(!e.fix.is_empty());
    }

    #[test]
    fn shortcuts_default_normalise_disable_and_reject_duplicates() {
        let mut c = Config::default();
        assert_eq!(c.get("shortcut_stop").as_deref(), Some("ctrl+alt+s"));
        c.set("shortcut_stop", "Option+Ctrl+K", h()).unwrap();
        assert_eq!(c.shortcut_stop, "ctrl+alt+k");
        c.set("shortcut_mute", "off", h()).unwrap();
        assert_eq!(c.shortcut_mute, "off");
        let e = c.set("shortcut_repeat", "ctrl+alt+k", h()).unwrap_err();
        assert!(e.why.contains("shortcut_stop"));
        assert_eq!(c.shortcut_repeat, "ctrl+alt+r");
        assert!(c.set("shortcut_repeat", "shift+k", h()).is_err());
        // Two disabled shortcuts never collide.
        c.set("shortcut_repeat", "off", h()).unwrap();
    }

    #[test]
    fn check_updates_defaults_on_and_can_be_turned_off() {
        let mut c = Config::default();
        assert_eq!(c.get("check_updates").as_deref(), Some("true"));
        c.set("check_updates", "false", h()).unwrap();
        assert!(!c.check_updates);
        assert!(c.set("check_updates", "maybe", h()).is_err());
    }

    #[test]
    fn old_config_without_shortcuts_gets_defaults() {
        let c: Config = toml::from_str("engine = \"say\"\n").unwrap();
        assert_eq!(c.shortcut_repeat, "ctrl+alt+r");
    }
}
