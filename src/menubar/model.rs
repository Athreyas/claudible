//! Pure menu model: what the menu looks like for a given state. No UI types.
use super::actions::{Action, DownloadStatus, JobStatus};
use super::voices::{kokoro_label, kokoro_split, VoiceCache, KOKORO_RECOMMENDED, SYSTEM_DEFAULT};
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
    pub download: DownloadStatus,
    /// Kokoro is the engine but espeak-ng is not installed.
    pub espeak_missing: bool,
    pub espeak_job: JobStatus,
    /// A newer version found by the update check.
    pub update: Option<String>,
    pub upgrade_job: JobStatus,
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
            download: DownloadStatus::Idle,
            espeak_missing: false,
            espeak_job: JobStatus::Idle,
            update: None,
            upgrade_job: JobStatus::Idle,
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
            download: super::actions::download_status(),
            espeak_missing: cfg.engine == EngineKind::Kokoro && !crate::deps::espeak_installed(),
            espeak_job: super::actions::espeak_job(),
            update: super::actions::update_available(),
            upgrade_job: super::actions::upgrade_job(),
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

fn disabled(label: &str) -> Item {
    Item::Entry(Entry {
        label: label.to_string(),
        enabled: false,
        checked: None,
        action: Action::SetVoice(String::new()),
        shortcut: None,
    })
}

fn voice_check(s: &MenuState, name: &str, label: &str) -> Item {
    let selected = match (&s.selected_voice, name) {
        (None, SYSTEM_DEFAULT) => true,
        (Some(sel), n) => sel == n,
        _ => false,
    };
    check(label, selected, Action::SetVoice(name.to_string()))
}

fn kokoro_voice_items(s: &MenuState) -> Vec<Item> {
    if !s.model_installed {
        // Show what the download brings instead of an empty list.
        let mut items = vec![
            download_item(s),
            Item::Separator,
            disabled("After the download:"),
        ];
        items.extend(
            KOKORO_RECOMMENDED
                .iter()
                .map(|v| disabled(&kokoro_label(v))),
        );
        return items;
    }
    let mut voices = s.voices.clone();
    if let Some(sel) = &s.selected_voice {
        if !voices.contains(sel) {
            voices.push(sel.clone());
        }
    }
    let (rec, rest) = kokoro_split(&voices);
    let mut items: Vec<Item> = Vec::new();
    if s.espeak_missing {
        items.push(espeak_item(s));
        items.push(Item::Separator);
    }
    items.extend(rec.iter().map(|v| voice_check(s, v, &kokoro_label(v))));
    if !rest.is_empty() {
        if !items.is_empty() {
            items.push(Item::Separator);
        }
        items.push(submenu(
            "More voices",
            rest.iter()
                .map(|v| voice_check(s, v, &kokoro_label(v)))
                .collect(),
        ));
    }
    if items.is_empty() {
        items.push(disabled("No voices found"));
    }
    items
}

fn voice_items(s: &MenuState) -> Vec<Item> {
    if s.engine == EngineKind::Kokoro {
        return kokoro_voice_items(s);
    }
    if s.voices.is_empty() {
        return vec![disabled("No voices found")];
    }
    let mut voices = s.voices.clone();
    if let Some(sel) = &s.selected_voice {
        if !voices.contains(sel) {
            voices.push(sel.clone());
        }
    }
    voices.iter().map(|v| voice_check(s, v, v)).collect()
}

/// Install espeak-ng from the menu, its progress, or a retry.
fn espeak_item(s: &MenuState) -> Item {
    match &s.espeak_job {
        JobStatus::Running => disabled("Installing espeak-ng\u{2026}"),
        JobStatus::Failed(_) => entry(
            "espeak-ng install failed \u{2013} Try again",
            Action::InstallEspeak,
        ),
        JobStatus::Idle => entry(
            "Install espeak-ng (Kokoro needs it)\u{2026}",
            Action::InstallEspeak,
        ),
    }
}

/// The update row at the top of the menu, when a newer version exists.
fn update_item(s: &MenuState) -> Option<Item> {
    let v = s.update.as_ref()?;
    Some(match &s.upgrade_job {
        JobStatus::Running => disabled(&format!("Updating to {v}\u{2026} (a few minutes)")),
        JobStatus::Failed(_) => entry("Update failed \u{2013} Try again", Action::Upgrade),
        JobStatus::Idle => entry(
            &format!("\u{2B06} Update available: {v} \u{2013} Install"),
            Action::Upgrade,
        ),
    })
}

/// The download row: start it, its progress, or a retry after a failure.
fn download_item(s: &MenuState) -> Item {
    match &s.download {
        DownloadStatus::Running(pct) => {
            disabled(&format!("Downloading Kokoro voice\u{2026} {pct}%"))
        }
        DownloadStatus::Failed(_) => entry(
            "Kokoro download failed \u{2013} Try again",
            Action::DownloadKokoro,
        ),
        DownloadStatus::Idle => entry("Download Kokoro voice\u{2026}", Action::DownloadKokoro),
    }
}

fn engine_items(s: &MenuState) -> Vec<Item> {
    let mut items = vec![
        check(
            "System voice",
            s.engine == EngineKind::Say,
            Action::SetEngine(EngineKind::Say),
        ),
        // Always clickable: without the model it selects Kokoro and starts
        // the download.
        check(
            "Kokoro voice",
            s.engine == EngineKind::Kokoro,
            Action::SetEngine(EngineKind::Kokoro),
        ),
    ];
    if !s.model_installed {
        items.push(download_item(s));
    } else if s.espeak_missing {
        items.push(espeak_item(s));
    }
    items
}

fn tooltip(s: &MenuState) -> String {
    let engine = match s.engine {
        EngineKind::Say => "system voice",
        EngineKind::Kokoro if s.model_installed && s.espeak_missing => {
            "Kokoro needs espeak-ng, using the system voice"
        }
        EngineKind::Kokoro if s.model_installed => "Kokoro voice",
        EngineKind::Kokoro => match &s.download {
            DownloadStatus::Running(_) => "downloading Kokoro, using the system voice meanwhile",
            _ => "Kokoro not downloaded, using the system voice",
        },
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
    let mut items: Vec<Item> = Vec::new();
    if let Some(u) = update_item(s) {
        items.push(u);
        items.push(Item::Separator);
    }
    items.extend([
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
    ]);
    MenuModel {
        title: if s.muted { "\u{1F507}" } else { "\u{1F50A}" },
        tooltip: tooltip(s),
        items,
    }
}
