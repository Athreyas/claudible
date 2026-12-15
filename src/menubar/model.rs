//! Pure menu model: what the menu looks like for a given state. No UI types.
use super::actions::Action;
use super::voices::{VoiceCache, SYSTEM_DEFAULT};
use crate::config::{Config, EngineKind, ReadMode, Speed};
use crate::paths::Paths;
use crate::shortcuts::Shortcuts;
use crate::{login_item, models, mute};

/// Everything the menu depends on. Compared to avoid needless rebuilds.
#[derive(Clone, PartialEq, Debug)]
pub struct MenuState {
    pub muted: bool,
    pub engine: EngineKind,
    pub speed: Speed,
    pub read_mode: ReadMode,
    pub code_notice: bool,
    pub archive_enabled: bool,
    /// `say`: the chosen voice (None = system default). Kokoro: the voice name.
    pub selected_voice: Option<String>,
    /// Voices for the current engine (`say`: starts with "System default").
    pub voices: Vec<String>,
    pub model_installed: bool,
    pub login_enabled: bool,
    pub last_reply_exists: bool,
    pub shortcuts: Shortcuts,
}

impl Default for MenuState {
    fn default() -> Self {
        MenuState {
            muted: false,
            engine: EngineKind::Say,
            speed: Speed::Normal,
            read_mode: ReadMode::FinalAnswer,
            code_notice: true,
            archive_enabled: false,
            selected_voice: None,
            voices: Vec::new(),
            model_installed: false,
            login_enabled: false,
            last_reply_exists: false,
            shortcuts: Shortcuts::default(),
        }
    }
}

impl MenuState {
    /// Read the state from config and flag files. Runs `say -v ?` once.
    pub fn load(paths: &Paths) -> MenuState {
        Self::load_cached(paths, &mut VoiceCache::default())
    }

    /// Like `load`, but reuses the voice list while the engine and model
    /// state are unchanged. A bad config falls back to defaults.
    pub fn load_cached(paths: &Paths, cache: &mut VoiceCache) -> MenuState {
        let cfg = Config::load(paths).unwrap_or_else(|_| Config::defaults_for(paths));
        let model_installed = models::is_installed(paths);
        let selected_voice = match cfg.engine {
            EngineKind::Say => cfg.voice.clone(),
            EngineKind::Kokoro => Some(cfg.kokoro_voice.clone()),
        };
        MenuState {
            muted: mute::is_muted(paths),
            engine: cfg.engine,
            speed: cfg.speed,
            read_mode: cfg.read_mode,
            code_notice: cfg.code_notice,
            archive_enabled: cfg.archive_enabled,
            selected_voice,
            voices: cache.get(paths, cfg.engine, model_installed),
            model_installed,
            login_enabled: login_item::is_enabled(&paths.launch_agents),
            last_reply_exists: crate::speech::last_reply(paths).is_some(),
            shortcuts: Shortcuts::from_config(
                &cfg.shortcut_stop,
                &cfg.shortcut_repeat,
                &cfg.shortcut_mute,
            ),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub label: String,
    pub enabled: bool,
    /// `Some` renders a check item.
    pub checked: Option<bool>,
    pub action: Action,
    /// Canonical shortcut text (e.g. `ctrl+alt+s`) shown beside the label.
    pub shortcut: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Item {
    Entry(Entry),
    Separator,
    Submenu { label: String, items: Vec<Item> },
}

#[derive(Clone, PartialEq, Debug)]
pub struct MenuModel {
    pub title: &'static str,
    pub tooltip: String,
    pub items: Vec<Item>,
}

fn find_entry<'a>(items: &'a [Item], label: &str) -> Option<&'a Entry> {
    items.iter().find_map(|i| match i {
        Item::Entry(e) if e.label == label => Some(e),
        Item::Submenu { items, .. } => find_entry(items, label),
        _ => None,
    })
}

impl MenuModel {
    /// First entry with this label, searching submenus too.
    pub fn entry(&self, label: &str) -> Option<&Entry> {
        find_entry(&self.items, label)
    }

    pub fn submenu(&self, label: &str) -> Option<&[Item]> {
        self.items.iter().find_map(|i| match i {
            Item::Submenu { label: l, items } if l == label => Some(items.as_slice()),
            _ => None,
        })
    }
}

fn entry(label: &str, action: Action) -> Item {
    Item::Entry(Entry {
        label: label.to_string(),
        enabled: true,
        checked: None,
        action,
        shortcut: None,
    })
}

fn check(label: &str, checked: bool, action: Action) -> Item {
    Item::Entry(Entry {
        label: label.to_string(),
        enabled: true,
        checked: Some(checked),
        action,
        shortcut: None,
    })
}

fn submenu(label: &str, items: Vec<Item>) -> Item {
    Item::Submenu {
        label: label.to_string(),
        items,
    }
}

fn voice_items(s: &MenuState) -> Vec<Item> {
    if s.voices.is_empty() {
        return vec![Item::Entry(Entry {
            label: "No voices found".to_string(),
            enabled: false,
            checked: None,
            action: Action::SetVoice(String::new()),
            shortcut: None,
        })];
    }
    let mut voices = s.voices.clone();
    if let Some(sel) = &s.selected_voice {
        if !voices.contains(sel) {
            voices.push(sel.clone());
        }
    }
    voices
        .iter()
        .map(|v| {
            let selected = match (&s.selected_voice, v.as_str()) {
                (None, SYSTEM_DEFAULT) => true,
                (Some(sel), name) => sel == name,
                _ => false,
            };
            check(v, selected, Action::SetVoice(v.clone()))
        })
        .collect()
}

fn engine_items(s: &MenuState) -> Vec<Item> {
    let mut items = vec![
        check(
            "System voice",
            s.engine == EngineKind::Say,
            Action::SetEngine(EngineKind::Say),
        ),
        Item::Entry(Entry {
            label: "Kokoro voice".to_string(),
            enabled: s.model_installed,
            checked: Some(s.engine == EngineKind::Kokoro),
            action: Action::SetEngine(EngineKind::Kokoro),
            shortcut: None,
        }),
    ];
    if !s.model_installed {
        items.push(entry(
            "Download Kokoro voice\u{2026}",
            Action::DownloadKokoro,
        ));
    }
    items
}

fn tooltip(s: &MenuState) -> String {
    let engine = match s.engine {
        EngineKind::Say => "system voice",
        EngineKind::Kokoro => "Kokoro voice",
    };
    if s.muted {
        format!("claudible: muted ({engine})")
    } else {
        format!("claudible: speaking replies ({engine})")
    }
}

pub fn build(s: &MenuState) -> MenuModel {
    let speeds = [
        ("Slow", Speed::Slow),
        ("Normal", Speed::Normal),
        ("Fast", Speed::Fast),
        ("Faster", Speed::Faster),
    ];
    let modes = [
        ("Final answer", ReadMode::FinalAnswer),
        ("Everything since my prompt", ReadMode::Everything),
        ("Short summary", ReadMode::Summary),
    ];
    let with_shortcut = |item: Item, sc: &Option<String>| match item {
        Item::Entry(e) => Item::Entry(Entry {
            shortcut: sc.clone(),
            ..e
        }),
        other => other,
    };
    let items = vec![
        with_shortcut(
            entry(
                if s.muted {
                    "Unmute voice"
                } else {
                    "Mute voice"
                },
                Action::ToggleMute,
            ),
            &s.shortcuts.mute,
        ),
        with_shortcut(
            entry("Stop current reading", Action::StopReading),
            &s.shortcuts.stop,
        ),
        Item::Entry(Entry {
            label: "Repeat last reply".to_string(),
            enabled: s.last_reply_exists,
            checked: None,
            action: Action::RepeatLast,
            shortcut: s.shortcuts.repeat.clone(),
        }),
        Item::Separator,
        submenu("Voice", voice_items(s)),
        submenu(
            "Speed",
            speeds
                .iter()
                .map(|(l, v)| check(l, s.speed == *v, Action::SetSpeed(*v)))
                .collect(),
        ),
        submenu("Engine", engine_items(s)),
        submenu(
            "Read",
            modes
                .iter()
                .map(|(l, v)| check(l, s.read_mode == *v, Action::SetReadMode(*v)))
                .collect(),
        ),
        check(
            "Speak 'code block skipped' notice",
            s.code_notice,
            Action::ToggleCodeNotice,
        ),
        check(
            "Save transcripts to Markdown",
            s.archive_enabled,
            Action::ToggleArchive,
        ),
        Item::Separator,
        entry("Test voice", Action::TestVoice),
        check("Start at login", s.login_enabled, Action::ToggleLoginItem),
        entry("Run doctor\u{2026}", Action::RunDoctor),
        entry("About claudible", Action::About),
        entry("Quit claudible", Action::Quit),
    ];
    MenuModel {
        title: if s.muted { "\u{1F507}" } else { "\u{1F50A}" },
        tooltip: tooltip(s),
        items,
    }
}
