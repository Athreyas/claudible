//! The menu-bar app. This file is the only one that touches `tray-icon` and
//! `tao`; everything it shows comes from the pure `model` and everything it
//! does goes through `actions`.
pub mod actions;
pub mod icon;
pub mod lock;
pub mod model;
pub mod panes;
pub mod voices;
#[cfg(target_os = "macos")]
pub mod window;

use crate::log::log;
use crate::models::RealInstaller;
use crate::notify::{Notifier, OsascriptNotifier};
use crate::paths::Paths;
use crate::shortcuts::{pretty, Shortcuts};
use crate::{Result, SezitError};
use actions::{Action, ActionCtx, RealSpawner};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use model::{build, same_shape, Item, MenuModel, MenuState};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{
    AboutMetadata, CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem,
    PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use voices::VoiceCache;

const POLL: Duration = Duration::from_secs(1);
const SELFTEST_RUN: Duration = Duration::from_secs(2);

/// Events forwarded into the tao loop.
enum Ev {
    Menu(MenuEvent),
    /// New state; `force` refreshes even if equal (after a click, so check
    /// marks that macOS toggled itself are put back).
    State(Box<MenuState>, bool),
    /// A global shortcut was pressed (hotkey id).
    Hotkey(u32),
    /// New keys are being pressed in the settings window, so ours must not act.
    Recording(bool),
    Quit,
}

type Proxy = EventLoopProxy<Ev>;
type Cache = Arc<Mutex<VoiceCache>>;

fn load_state(paths: &Paths, cache: &Cache) -> MenuState {
    let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
    MenuState::load_cached(paths, &mut c)
}

/// The live counterpart of one `Item`.
enum Row {
    Plain(MenuItem),
    Check(CheckMenuItem),
    Submenu(Submenu, Vec<Row>),
    /// Never changes: separators and headers.
    Fixed(PredefinedMenuItem),
}

impl Row {
    fn new(item: &Item) -> Row {
        match item {
            Item::Separator => Row::Fixed(PredefinedMenuItem::separator()),
            Item::Header(label) => Row::Fixed(PredefinedMenuItem::section_header(label)),
            Item::Entry(e) => {
                // Shown beside the label; the global hotkey does the real work.
                let accel = e
                    .shortcut
                    .as_deref()
                    .and_then(|s| s.parse::<Accelerator>().ok());
                match e.checked {
                    Some(c) => Row::Check(CheckMenuItem::new(&e.label, e.enabled, c, accel)),
                    None => Row::Plain(MenuItem::new(&e.label, e.enabled, accel)),
                }
            }
            Item::Submenu { label, items } => {
                let sub = Submenu::new(label, true);
                let rows: Vec<Row> = items.iter().map(Row::new).collect();
                for r in &rows {
                    let _ = sub.append(r.item());
                }
                Row::Submenu(sub, rows)
            }
        }
    }

    fn item(&self) -> &dyn IsMenuItem {
        match self {
            Row::Plain(i) => i,
            Row::Check(i) => i,
            Row::Submenu(i, _) => i,
            Row::Fixed(i) => i,
        }
    }

    /// Show `item`, which has the same shape as the one this row was built
    /// for, and note what a click on it does.
    fn update(&self, item: &Item, ids: &mut HashMap<MenuId, Action>) {
        match (self, item) {
            (Row::Plain(i), Item::Entry(e)) => {
                i.set_text(&e.label);
                i.set_enabled(e.enabled);
                ids.insert(i.id().clone(), e.action.clone());
            }
            (Row::Check(i), Item::Entry(e)) => {
                i.set_text(&e.label);
                i.set_enabled(e.enabled);
                i.set_checked(e.checked == Some(true));
                ids.insert(i.id().clone(), e.action.clone());
            }
            (Row::Submenu(_, rows), Item::Submenu { items, .. }) => {
                for (r, i) in rows.iter().zip(items) {
                    r.update(i, ids);
                }
            }
            _ => {}
        }
    }
}

fn about_metadata() -> AboutMetadata {
    AboutMetadata {
        name: Some("Sezit".to_string()),
        version: Some(env!("CARGO_PKG_VERSION").to_string()),
        copyright: Some("Copyright \u{a9} 2026 Athreyas Yelishetti".to_string()),
        credits: Some(format!(
            "Reads Claude Code\u{2019}s replies aloud.\n{}",
            crate::SAID
        )),
        icon: tray_icon::menu::Icon::from_rgba(
            icon::tile_rgba(icon::ABOUT_SIZE),
            icon::ABOUT_SIZE,
            icon::ABOUT_SIZE,
        )
        .ok(),
        ..AboutMetadata::default()
    }
}

/// Holds the standard About item, which is what opens the standard window. It
/// lives outside the visible menu because on its own it opens the window
/// behind other apps: a menu-bar app is never the active one.
fn about_menu() -> Menu {
    let menu = Menu::new();
    let _ = menu.append(&PredefinedMenuItem::about(None, Some(about_metadata())));
    menu
}

/// Open the About window in front of everything. Main thread only.
#[cfg(target_os = "macos")]
fn show_about(menu: &Menu) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use tray_icon::menu::ContextMenu;
    let ns_menu = menu.ns_menu().cast::<AnyObject>();
    // SAFETY: called from the event loop on the main thread; `ns_menu` is the
    // live NSMenu owned by `menu`, whose first item is the About item.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
        let _: () = msg_send![ns_menu, performActionForItemAtIndex: 0isize];
    }
}

#[cfg(not(target_os = "macos"))]
fn show_about(_menu: &Menu) {}

/// The shortcuts that work while a window of ours is in front. A menu-bar app
/// shows no menu bar, but macOS still looks here for ⌘W.
#[cfg(target_os = "macos")]
fn window_shortcuts() -> Menu {
    let menu = Menu::new();
    let file = Submenu::new("File", true);
    let _ = file.append(&PredefinedMenuItem::close_window(None));
    let _ = menu.append(&file);
    menu.init_for_nsapp();
    menu
}

/// The menu as last shown, with what a click on each item does.
struct LiveMenu {
    rows: Vec<Row>,
    items: Vec<Item>,
    ids: HashMap<MenuId, Action>,
}

impl LiveMenu {
    fn new(items: &[Item]) -> (Menu, LiveMenu) {
        let rows: Vec<Row> = items.iter().map(Row::new).collect();
        let menu = Menu::new();
        for r in &rows {
            let _ = menu.append(r.item());
        }
        let mut live = LiveMenu {
            rows,
            items: Vec::new(),
            ids: HashMap::new(),
        };
        live.fill(items);
        (menu, live)
    }

    fn fill(&mut self, items: &[Item]) {
        self.ids.clear();
        for (r, i) in self.rows.iter().zip(items) {
            r.update(i, &mut self.ids);
        }
        self.items = items.to_vec();
    }

    /// Show `items`. Returns a new menu only when the old one can't simply be
    /// updated, because swapping the menu closes it under the user's pointer.
    fn show(&mut self, items: &[Item]) -> Option<Menu> {
        if same_shape(&self.items, items) {
            self.fill(items);
            return None;
        }
        let (menu, live) = LiveMenu::new(items);
        *self = live;
        Some(menu)
    }
}

/// The menu-bar icon. A template image: macOS draws it white or black to
/// match the other icons.
fn tray_image(muted: bool) -> Option<Icon> {
    Icon::from_rgba_with_scale(
        icon::template_rgba(muted),
        icon::SIZE,
        icon::SIZE,
        f64::from(icon::SCALE),
    )
    .ok()
}

/// Run an action off the UI thread, then push a fresh state to the loop.
fn dispatch(action: Action, paths: &Paths, bin: &Path, proxy: &Proxy, cache: &Cache) {
    let (paths, bin, proxy, cache) = (
        paths.clone(),
        bin.to_path_buf(),
        proxy.clone(),
        cache.clone(),
    );
    std::thread::spawn(move || {
        let notifier = OsascriptNotifier;
        let ctx = ActionCtx {
            bin,
            spawner: &RealSpawner,
            installer: &RealInstaller,
            notifier: &notifier,
        };
        actions::run(action, &paths, &ctx);
        let state = load_state(&paths, &cache);
        let _ = proxy.send_event(Ev::State(Box::new(state), true));
    });
}

/// Poll the files the CLI changes (config, mute flag, last reply, login
/// item) and forward the state. The loop drops one that changes nothing. It
/// can't be dropped here: a mute from the menu that a terminal takes back
/// between two looks would look like no change, and the menu would keep it.
fn spawn_poller(paths: Paths, cache: Cache, proxy: Proxy) {
    std::thread::spawn(move || loop {
        std::thread::sleep(POLL);
        let now = load_state(&paths, &cache);
        if proxy.send_event(Ev::State(Box::new(now), false)).is_err() {
            return;
        }
    });
}

/// Global shortcuts. Registered on the main thread; re-registered whenever
/// the configured set changes.
struct Hotkeys {
    mgr: Option<GlobalHotKeyManager>,
    active: Vec<HotKey>,
    actions: HashMap<u32, Action>,
    current: Option<Shortcuts>,
}

impl Hotkeys {
    fn new(paths: &Paths) -> Hotkeys {
        let mgr = GlobalHotKeyManager::new()
            .map_err(|e| log(paths, &format!("keyboard shortcuts unavailable: {e}")))
            .ok();
        Hotkeys {
            mgr,
            active: Vec::new(),
            actions: HashMap::new(),
            current: None,
        }
    }

    /// Register `wanted`, replacing the previous set. Shortcuts another app
    /// already holds are skipped, logged and (unless `quiet`) notified.
    fn apply(&mut self, wanted: &Shortcuts, paths: &Paths, quiet: bool) {
        if self.current.as_ref() == Some(wanted) {
            return;
        }
        self.current = Some(wanted.clone());
        let Some(mgr) = &self.mgr else { return };
        let _ = mgr.unregister_all(&self.active);
        self.active.clear();
        self.actions.clear();
        let mut failed = Vec::new();
        for (sc, action) in [
            (&wanted.stop, Action::StopReading),
            (&wanted.repeat, Action::RepeatLast),
            (&wanted.mute, Action::ToggleMute),
        ] {
            let Some(text) = sc else { continue };
            let Ok(hk) = text.parse::<HotKey>() else {
                continue;
            };
            match mgr.register(hk) {
                Ok(()) => {
                    self.actions.insert(hk.id(), action);
                    self.active.push(hk);
                }
                Err(e) => {
                    log(paths, &format!("can't register shortcut {text}: {e}"));
                    failed.push(pretty(text));
                }
            }
        }
        if !failed.is_empty() && !quiet {
            OsascriptNotifier.notify(
                "Sezit",
                &format!(
                    "Shortcut {} is in use by another app. Change it in Settings, under Shortcuts.",
                    failed.join(", ")
                ),
            );
        }
    }
}

const UPDATE_FIRST: Duration = Duration::from_secs(20);
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After a failed check, for example with no network yet at login.
const UPDATE_RETRY: Duration = Duration::from_secs(15 * 60);

/// Ask crates.io for a newer sezit now and then (only while
/// `check_updates` is on), and show it in the menu. Failures only log.
fn spawn_update_checker(paths: Paths) {
    std::thread::spawn(move || {
        std::thread::sleep(UPDATE_FIRST);
        loop {
            // An unreadable config may hold `check_updates = false`: don't check.
            let enabled = crate::config::Config::load(&paths).is_ok_and(|c| c.check_updates);
            let checked = if enabled {
                actions::check_for_update(&paths, Some(&OsascriptNotifier))
            } else {
                actions::set_update_available(None);
                true
            };
            std::thread::sleep(if checked { UPDATE_EVERY } else { UPDATE_RETRY });
        }
    });
}

fn fatal(e: &SezitError) -> ! {
    eprintln!("Error: {}\n  Why: {}\n  Fix: {}", e.what, e.why, e.fix);
    std::process::exit(1);
}

fn set_tray_image(tray: &TrayIcon, muted: bool) {
    #[cfg(target_os = "macos")]
    let _ = tray.set_icon_templated(tray_image(muted));
    #[cfg(not(target_os = "macos"))]
    let _ = tray.set_icon(tray_image(muted));
}

fn build_tray(model: &MenuModel, menu: Menu) -> Result<TrayIcon> {
    let mut tray = TrayIconBuilder::new()
        .with_tooltip(&model.tooltip)
        // Like other menu bar extras, any click opens the menu.
        .with_menu(Box::new(menu));
    if let Some(i) = tray_image(model.muted) {
        #[cfg(target_os = "macos")]
        {
            tray = tray.with_icon_templated(i);
        }
        #[cfg(not(target_os = "macos"))]
        {
            tray = tray.with_icon(i);
        }
    }
    tray.build().map_err(|e| {
        SezitError::new(
            "Can't create the menu-bar icon",
            e.to_string(),
            "Run sezit from a logged-in desktop session",
        )
    })
}

/// Say that the Mac app has to be moved to Applications first.
pub fn ask_to_move() {
    #[cfg(target_os = "macos")]
    window::ask_to_move();
}

/// How the menu-bar app was started.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Start {
    /// At login, or from a terminal: only the icon.
    Quiet,
    /// The Mac app was opened: show Settings until Claude Code is connected.
    Opened,
    /// Show the icon for about two seconds and exit 0.
    Selftest,
}

/// Run the menu-bar app until Quit. Returns early (Ok) if another instance is running.
pub fn run(paths: &Paths, bin: &Path, start: Start) -> Result<()> {
    let selftest = start == Start::Selftest;
    let Some(_lock) = lock::acquire(paths)? else {
        return Ok(());
    };
    let cache: Cache = Arc::new(Mutex::new(VoiceCache::default()));
    let initial = load_state(paths, &cache);

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Accessory); // no Dock icon
    let proxy = event_loop.create_proxy();
    {
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e| {
            let _ = p.send_event(Ev::Menu(e));
        })));
        let p = proxy.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state() == HotKeyState::Pressed {
                let _ = p.send_event(Ev::Hotkey(e.id()));
            }
        }));
    }
    spawn_poller(paths.clone(), cache.clone(), proxy.clone());
    if !selftest {
        spawn_update_checker(paths.clone());
    }
    if selftest {
        let p = proxy.clone();
        let again = initial.clone();
        std::thread::spawn(move || {
            std::thread::sleep(SELFTEST_RUN / 2);
            let _ = p.send_event(Ev::State(Box::new(again), true)); // exercise a rebuild
            std::thread::sleep(SELFTEST_RUN / 2);
            let _ = p.send_event(Ev::Quit);
        });
    }

    let (paths, bin): (Paths, PathBuf) = (paths.clone(), bin.to_path_buf());
    let mut tray: Option<TrayIcon> = None;
    let mut hotkeys: Option<Hotkeys> = None;
    let mut live: Option<LiveMenu> = None;
    let mut about: Option<Menu> = None;
    #[cfg(target_os = "macos")]
    let mut settings: Option<(window::SettingsWindow, Menu)> = None;
    #[cfg(target_os = "macos")]
    let show_settings = {
        let (paths, bin, proxy, cache) = (paths.clone(), bin.clone(), proxy.clone(), cache.clone());
        move |settings: &mut Option<(window::SettingsWindow, Menu)>, current: &MenuState| {
            if settings.is_none() {
                let (home, record) = (paths.home.clone(), proxy.clone());
                let (paths, bin, proxy, cache) =
                    (paths.clone(), bin.clone(), proxy.clone(), cache.clone());
                let send = move |a| dispatch(a, &paths, &bin, &proxy, &cache);
                let record = move |on| {
                    let _ = record.send_event(Ev::Recording(on));
                };
                *settings =
                    window::SettingsWindow::new(Rc::new(send), Rc::new(record), home, current)
                        .map(|w| (w, window_shortcuts()));
            }
            if let Some((w, _)) = settings {
                w.open(current);
            }
        }
    };
    let mut recording = false;
    let mut current = initial;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                // The tray icon must be created on the main thread once the loop runs.
                let model = build(&current);
                let (menu, l) = LiveMenu::new(&model.items);
                live = Some(l);
                match build_tray(&model, menu) {
                    Ok(t) => tray = Some(t),
                    Err(e) => fatal(&e),
                }
                let mut hk = Hotkeys::new(&paths);
                hk.apply(&current.shortcuts, &paths, selftest);
                hotkeys = Some(hk);
                #[cfg(target_os = "macos")]
                if start == Start::Opened && current.connection != model::Connection::Here {
                    show_settings(&mut settings, &current);
                }
            }
            // The app was opened again while running: the way to it when the
            // menu bar has no room for the icon.
            #[cfg(target_os = "macos")]
            Event::Reopen { .. } => show_settings(&mut settings, &current),
            Event::UserEvent(Ev::State(state, force)) => {
                if force || *state != current {
                    let was_muted = current.muted;
                    current = *state;
                    let model = build(&current);
                    if let (Some(t), Some(l)) = (&tray, &mut live) {
                        if model.muted != was_muted {
                            set_tray_image(t, model.muted);
                        }
                        let _ = t.set_tooltip(Some(&model.tooltip));
                        if let Some(menu) = l.show(&model.items) {
                            t.set_menu(Some(Box::new(menu)));
                        }
                    }
                    if let Some(hk) = hotkeys.as_mut().filter(|_| !recording) {
                        hk.apply(&current.shortcuts, &paths, selftest);
                    }
                    #[cfg(target_os = "macos")]
                    if let Some((w, _)) = &settings {
                        w.update(&current);
                    }
                }
            }
            Event::UserEvent(Ev::Recording(on)) => {
                recording = on;
                if let Some(hk) = &mut hotkeys {
                    let none = Shortcuts::default();
                    let wanted = if on { &none } else { &current.shortcuts };
                    hk.apply(wanted, &paths, true);
                }
            }
            Event::UserEvent(Ev::Hotkey(id)) => {
                if let Some(a) = hotkeys.as_ref().and_then(|h| h.actions.get(&id)) {
                    dispatch(a.clone(), &paths, &bin, &proxy, &cache);
                }
            }
            Event::UserEvent(Ev::Menu(e)) => match live.as_ref().and_then(|l| l.ids.get(&e.id)) {
                Some(Action::Quit) => *flow = ControlFlow::Exit,
                #[cfg(target_os = "macos")]
                Some(Action::Settings) => show_settings(&mut settings, &current),
                Some(Action::About) => show_about(about.get_or_insert_with(about_menu)),
                Some(a) => dispatch(a.clone(), &paths, &bin, &proxy, &cache),
                None => {}
            },
            Event::UserEvent(Ev::Quit) => *flow = ControlFlow::Exit,
            _ => {}
        }
    })
}
