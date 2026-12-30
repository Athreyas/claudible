//! Pure menu model: what the menu looks like for a given state. No UI types.
use super::actions::{Action, DownloadStatus, Health, JobStatus, UpdateCheck};
use super::voices::{kokoro_label, kokoro_split, VoiceCache, SYSTEM_DEFAULT};
use crate::config::{Config, EngineKind, ReadMode, Speed};
use crate::engine::kokoro::phonemize::{espeak, Espeak};
use crate::heard::{self, Heard};
use crate::helper::{self, Source};
use crate::hooks::{self, Blocked};
use crate::paths::Paths;
use crate::shortcuts::Shortcuts;
use crate::upgrade::Renewal;
use crate::{login_item, models, mute};
use std::path::{Path, PathBuf};

/// Whose hooks Claude Code runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Connection {
    None,
    /// Claudible's: this app under its old name.
    OldName,
    /// Another copy's, such as one from cargo beside the Mac app.
    Elsewhere,
    /// A copy that is no longer there.
    Gone,
    Here,
}

impl Connection {
    fn load(paths: &Paths) -> Connection {
        if crate::hooks::has_old_hooks(&paths.claude_settings) {
            return Connection::OldName;
        }
        if !crate::doctor::connected(&paths.claude_settings) {
            return Connection::None;
        }
        let here = crate::bundle::this_program();
        let theirs = crate::hooks::our_programs(&paths.claude_settings);
        if theirs.iter().all(|p| p == here) {
            Connection::Here
        } else if theirs.iter().any(|p| p.is_absolute() && !p.exists()) {
            Connection::Gone
        } else {
            Connection::Elsewhere
        }
    }
}

fn blocked(paths: &Paths) -> Option<Blocked> {
    // A profile takes a program to read, so only once.
    static PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    hooks::blocked(&paths.claude_settings, Path::new(hooks::MANAGED_DIR)).or_else(|| {
        PROFILE
            .get_or_init(hooks::blocked_by_profile)
            .then_some(Blocked::Organization)
    })
}

/// Everything the menu depends on. Compared to avoid needless updates.
#[derive(Clone, PartialEq, Debug)]
pub struct MenuState {
    pub muted: bool,
    /// A reply is being read aloud right now.
    pub speaking: bool,
    pub engine: EngineKind,
    pub speed: Speed,
    pub read_mode: ReadMode,
    pub code_notice: bool,
    pub archive_enabled: bool,
    /// The chosen system voice (None = system default).
    pub say_voice: Option<String>,
    pub kokoro_voice: String,
    /// Installed system voices, starting with "System Default".
    pub say_voices: Vec<String>,
    /// Kokoro voices; empty until the model is installed.
    pub kokoro_voices: Vec<String>,
    pub model_installed: bool,
    pub login_enabled: bool,
    pub last_reply_exists: bool,
    pub shortcuts: Shortcuts,
    pub download: DownloadStatus,
    /// No espeak-ng works, so the natural voices can't be used.
    pub espeak_missing: bool,
    /// There is one, but it is broken.
    pub espeak_broken: bool,
    /// Homebrew, which installs it, isn't here either.
    pub no_brew: bool,
    pub espeak_job: JobStatus,
    /// Who installed the one that is there, working or not.
    pub espeak_from: Option<Source>,
    /// Why it doesn't work.
    pub espeak_why: Option<String>,
    /// How the last install or repair from here went.
    pub espeak_last: Option<helper::Last>,
    /// A newer version found by the update check.
    pub update: Option<String>,
    pub upgrade_job: JobStatus,
    // The rest is shown only in the settings window.
    pub summary_sentences: u8,
    pub archive_dir: PathBuf,
    pub check_updates: bool,
    pub update_check: UpdateCheck,
    pub connection: Connection,
    /// What keeps Claude Code from running the hooks, if anything.
    pub blocked: Option<Blocked>,
    /// What became of the last reply.
    pub heard: Option<Heard>,
    /// When the last reply arrived, also at a copy too old to note the above.
    pub last_reply_at: Option<u64>,
    pub renewal: Renewal,
    pub health: Health,
}

impl Default for MenuState {
    fn default() -> Self {
        MenuState {
            muted: false,
            speaking: false,
            engine: EngineKind::Say,
            speed: Speed::Normal,
            read_mode: ReadMode::FinalAnswer,
            code_notice: true,
            archive_enabled: false,
            say_voice: None,
            kokoro_voice: "af_heart".to_string(),
            say_voices: Vec::new(),
            kokoro_voices: Vec::new(),
            model_installed: false,
            login_enabled: false,
            last_reply_exists: false,
            shortcuts: Shortcuts::default(),
            download: DownloadStatus::Idle,
            espeak_missing: false,
            espeak_broken: false,
            no_brew: false,
            espeak_job: JobStatus::Idle,
            espeak_from: None,
            espeak_why: None,
            espeak_last: None,
            update: None,
            upgrade_job: JobStatus::Idle,
            summary_sentences: 3,
            archive_dir: PathBuf::new(),
            check_updates: true,
            update_check: UpdateCheck::Never,
            connection: Connection::Here,
            blocked: None,
            heard: None,
            last_reply_at: None,
            renewal: Renewal::Itself,
            health: Health::Unknown,
        }
    }
}

impl MenuState {
    /// Read the state from config and flag files. Runs `say -v ?` once.
    pub fn load(paths: &Paths) -> MenuState {
        Self::load_cached(paths, &mut VoiceCache::default())
    }

    /// Like `load`, but reuses the voice lists. A bad config falls back to
    /// defaults.
    pub fn load_cached(paths: &Paths, cache: &mut VoiceCache) -> MenuState {
        let cfg = Config::load(paths).unwrap_or_else(|_| Config::defaults_for(paths));
        let model_installed = models::is_installed(paths);
        let espeak = espeak();
        let espeak_missing = !matches!(espeak, Espeak::Ready(_));
        MenuState {
            muted: mute::is_muted(paths),
            speaking: crate::speech::is_speaking(paths),
            engine: cfg.engine,
            speed: cfg.speed,
            read_mode: cfg.read_mode,
            code_notice: cfg.code_notice,
            archive_enabled: cfg.archive_enabled,
            say_voice: cfg.voice.clone(),
            kokoro_voice: cfg.kokoro_voice.clone(),
            say_voices: cache.say(),
            kokoro_voices: cache.kokoro(paths, model_installed),
            model_installed,
            login_enabled: login_item::is_enabled(&paths.launch_agents),
            last_reply_exists: crate::speech::last_reply(paths).is_some(),
            shortcuts: Shortcuts::from_config(
                &cfg.shortcut_stop,
                &cfg.shortcut_repeat,
                &cfg.shortcut_mute,
            ),
            download: super::actions::download_status(),
            espeak_missing,
            espeak_broken: matches!(espeak, Espeak::Broken(..)),
            no_brew: espeak_missing && crate::deps::find_brew().is_none(),
            espeak_job: super::actions::espeak_job(),
            espeak_from: match &espeak {
                Espeak::Ready(bin) | Espeak::Broken(bin, _) => Some(Source::of(bin)),
                Espeak::Missing => None,
            },
            espeak_why: match &espeak {
                Espeak::Broken(_, why) => Some(why.clone()),
                _ => None,
            },
            espeak_last: helper::last(paths),
            update: super::actions::update_available(),
            upgrade_job: super::actions::upgrade_job(),
            summary_sentences: cfg.summary_sentences,
            archive_dir: cfg.archive_dir.clone(),
            check_updates: cfg.check_updates,
            update_check: super::actions::update_check(),
            connection: Connection::load(paths),
            blocked: blocked(paths),
            heard: heard::last(paths),
            last_reply_at: std::fs::metadata(&paths.last_reply)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
            renewal: crate::upgrade::this_install().renewal(super::actions::app_download()),
            health: super::actions::health(),
        }
    }

    /// The engine a reply is spoken with now: without its model, Kokoro
    /// falls back to the system voice.
    pub fn speaking_engine(&self) -> EngineKind {
        if self.model_installed && !self.espeak_missing {
            self.engine
        } else {
            EngineKind::Say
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
    /// Title of the group below it; can't be chosen.
    Header(String),
    Submenu {
        label: String,
        items: Vec<Item>,
    },
}

#[derive(Clone, PartialEq, Debug)]
pub struct MenuModel {
    /// Which menu-bar icon to show.
    pub muted: bool,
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

/// Whether `b` can be shown by updating the menu built for `a` in place.
/// Replacing a menu closes it if it is open, so this is worth checking.
pub fn same_shape(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|pair| match pair {
            (Item::Entry(x), Item::Entry(y)) => {
                x.checked.is_some() == y.checked.is_some() && x.shortcut == y.shortcut
            }
            (
                Item::Submenu {
                    label: x,
                    items: xs,
                },
                Item::Submenu {
                    label: y,
                    items: ys,
                },
            ) => x == y && same_shape(xs, ys),
            (x, y) => x == y,
        })
}

fn entry(label: &str, action: Action) -> Entry {
    Entry {
        label: label.to_string(),
        enabled: true,
        checked: None,
        action,
        shortcut: None,
    }
}

impl Entry {
    fn enabled(self, enabled: bool) -> Entry {
        Entry { enabled, ..self }
    }

    fn checked(self, checked: bool) -> Entry {
        Entry {
            checked: Some(checked),
            ..self
        }
    }

    fn shortcut(self, shortcut: &Option<String>) -> Entry {
        Entry {
            shortcut: shortcut.clone(),
            ..self
        }
    }
}

impl From<Entry> for Item {
    fn from(e: Entry) -> Item {
        Item::Entry(e)
    }
}

fn check(label: &str, checked: bool, action: Action) -> Item {
    entry(label, action).checked(checked).into()
}

fn submenu(label: &str, items: Vec<Item>) -> Item {
    Item::Submenu {
        label: label.to_string(),
        items,
    }
}

fn header(label: &str) -> Item {
    Item::Header(label.to_string())
}

/// The update row at the top of the menu, when a newer version exists.
fn update_item(s: &MenuState) -> Option<Item> {
    let v = s.update.as_ref()?;
    if s.renewal != Renewal::Itself {
        // Settings says how, under Updates.
        return Some(entry(&format!("Sezit {v} Is Available"), Action::Settings).into());
    }
    let row = |label: &str| entry(label, Action::Upgrade);
    Some(
        match &s.upgrade_job {
            JobStatus::Running => row(&format!("Updating to Sezit {v}\u{2026}")).enabled(false),
            JobStatus::Failed(_) => row("Update Failed \u{2013} Try Again"),
            JobStatus::Idle => row(&format!("Update to Sezit {v}")),
        }
        .into(),
    )
}

/// The download row: start it, its progress, or a retry after a failure.
fn download_item(s: &MenuState) -> Item {
    let row = |label: &str| entry(label, Action::DownloadKokoro);
    match &s.download {
        DownloadStatus::Running(pct) => {
            row(&format!("Downloading Natural Voices\u{2026} {pct}%")).enabled(false)
        }
        DownloadStatus::Failed(_) => row("Download Failed \u{2013} Try Again"),
        DownloadStatus::Idle => row("Download Natural Voices (350 MB)"),
    }
    .into()
}

/// Install espeak-ng from the menu, its progress, or a retry.
fn espeak_item(s: &MenuState) -> Item {
    let row = |label: &str| entry(label, Action::InstallEspeak);
    match &s.espeak_job {
        JobStatus::Running => row("Installing espeak-ng\u{2026}").enabled(false),
        _ if s.no_brew => entry(
            "Get Homebrew to Install espeak-ng\u{2026}",
            Action::GetHomebrew,
        ),
        JobStatus::Failed(_) => row("Install Failed \u{2013} Try Again"),
        JobStatus::Idle if s.espeak_broken => row("Repair espeak-ng for Natural Voices"),
        JobStatus::Idle => row("Install espeak-ng for Natural Voices"),
    }
    .into()
}

/// Voices are shown in two parts: a few up front and the rest one level
/// down. The voice in use is always up front, so its check mark is visible.
fn voice_group(
    front: Vec<String>,
    rest: Vec<String>,
    selected: &str,
    more: &str,
    item: impl Fn(&str) -> Item,
) -> Vec<Item> {
    let mut front = front;
    if !front.iter().any(|v| v == selected) {
        front.push(selected.to_string());
    }
    let rest: Vec<Item> = rest
        .iter()
        .filter(|v| !front.contains(v))
        .map(|v| item(v))
        .collect();
    let mut items: Vec<Item> = front.iter().map(|v| item(v)).collect();
    if !rest.is_empty() {
        items.push(submenu(more, rest));
    }
    items
}

/// Every voice in one place. Choosing one also switches to its engine.
fn voice_items(s: &MenuState) -> Vec<Item> {
    let engine = s.speaking_engine();
    let mut items = vec![header("Natural Voices (Kokoro)")];
    if s.espeak_missing {
        // Voices that can't speak aren't offered, only what they need.
        items.push(espeak_item(s));
        if s.engine == EngineKind::Kokoro {
            items.push(header(&format!(
                "{} Is Still Your Choice",
                kokoro_label(&s.kokoro_voice)
            )));
        }
    } else if s.model_installed {
        let (rec, rest) = kokoro_split(&s.kokoro_voices);
        items.extend(voice_group(
            rec,
            rest,
            &s.kokoro_voice,
            "More Natural Voices",
            |v| {
                check(
                    &kokoro_label(v),
                    engine == EngineKind::Kokoro && v == s.kokoro_voice,
                    Action::SetVoice(EngineKind::Kokoro, v.to_string()),
                )
            },
        ));
    } else {
        items.push(download_item(s));
    }

    let selected = s.say_voice.as_deref().unwrap_or(SYSTEM_DEFAULT);
    items.extend([Item::Separator, header("System Voices")]);
    items.extend(voice_group(
        vec![SYSTEM_DEFAULT.to_string()],
        s.say_voices.clone(),
        selected,
        "More System Voices",
        |v| {
            check(
                v,
                engine == EngineKind::Say && v == selected,
                Action::SetVoice(EngineKind::Say, v.to_string()),
            )
        },
    ));
    items.extend([
        Item::Separator,
        entry("Play Sample", Action::TestVoice).into(),
    ]);
    items
}

fn speed_items(s: &MenuState) -> Vec<Item> {
    [
        ("Slow", Speed::Slow),
        ("Normal", Speed::Normal),
        ("Fast", Speed::Fast),
        ("Faster", Speed::Faster),
    ]
    .iter()
    .map(|(l, v)| check(l, s.speed == *v, Action::SetSpeed(*v)))
    .collect()
}

fn read_items(s: &MenuState) -> Vec<Item> {
    let mut items: Vec<Item> = [
        ("Final Answer", ReadMode::FinalAnswer),
        ("Everything Since My Prompt", ReadMode::Everything),
        ("Short Summary", ReadMode::Summary),
    ]
    .iter()
    .map(|(l, v)| check(l, s.read_mode == *v, Action::SetReadMode(*v)))
    .collect();
    items.extend([
        Item::Separator,
        check(
            "Announce Skipped Code",
            s.code_notice,
            Action::ToggleCodeNotice,
        ),
    ]);
    items
}

fn tooltip(s: &MenuState) -> String {
    let voice = match s.engine {
        EngineKind::Say => "system voice",
        EngineKind::Kokoro if s.espeak_missing => "Kokoro needs espeak-ng, using the system voice",
        EngineKind::Kokoro if s.model_installed => "Kokoro voice",
        EngineKind::Kokoro => match &s.download {
            DownloadStatus::Running(_) => "downloading Kokoro, using the system voice meanwhile",
            _ => "Kokoro not downloaded, using the system voice",
        },
    };
    let state = if s.muted { "muted" } else { "reading replies" };
    format!("Sezit: {state} ({voice})")
}

/// The menu, following Apple's guidelines for menus and menu bar extras:
/// frequent actions first, related items grouped, title-style labels,
/// unavailable items dimmed, About and Quit last.
pub fn build(s: &MenuState) -> MenuModel {
    let mut items: Vec<Item> = Vec::new();
    if let Some(u) = update_item(s) {
        items.extend([u, Item::Separator]);
    }
    items.extend([
        entry(if s.muted { "Unmute" } else { "Mute" }, Action::ToggleMute)
            .shortcut(&s.shortcuts.mute)
            .into(),
        entry("Stop Reading", Action::StopReading)
            .enabled(s.speaking)
            .shortcut(&s.shortcuts.stop)
            .into(),
        entry("Repeat Last Reply", Action::RepeatLast)
            .enabled(s.last_reply_exists)
            .shortcut(&s.shortcuts.repeat)
            .into(),
        Item::Separator,
        submenu("Voice", voice_items(s)),
        submenu("Speed", speed_items(s)),
        submenu("Read Aloud", read_items(s)),
        Item::Separator,
        check("Save Transcripts", s.archive_enabled, Action::ToggleArchive),
        check("Open at Login", s.login_enabled, Action::ToggleLoginItem),
        Item::Separator,
        entry("Settings\u{2026}", Action::Settings)
            .shortcut(&Some("cmd+,".to_string()))
            .into(),
        entry("Check for Problems", Action::RunDoctor).into(),
        entry("About Sezit", Action::About).into(),
        entry("Quit Sezit", Action::Quit)
            .shortcut(&Some("cmd+q".to_string()))
            .into(),
    ]);
    MenuModel {
        muted: s.muted,
        tooltip: tooltip(s),
        items,
    }
}
