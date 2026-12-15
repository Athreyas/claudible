//! The menu-bar app. This file is the only one that touches `tray-icon` and
//! `tao`; everything it shows comes from the pure `model` and everything it
//! does goes through `actions`.
pub mod actions;
pub mod lock;
pub mod model;
pub mod voices;

use crate::login_item::RealLaunchCtl;
use crate::models::RealInstaller;
use crate::notify::OsascriptNotifier;
use crate::paths::Paths;
use crate::{ClaudibleError, Result};
use actions::{Action, ActionCtx, RealSpawner};
use model::{build, Item, MenuModel, MenuState};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use voices::VoiceCache;

const POLL: Duration = Duration::from_secs(1);
const SELFTEST_RUN: Duration = Duration::from_secs(2);

/// Events forwarded into the tao loop.
enum Ev {
    Tray(TrayIconEvent),
    Menu(MenuEvent),
    /// New state; `force` rebuilds even if equal (after a click, so check
    /// marks that macOS toggled itself are put back).
    State(Box<MenuState>, bool),
    Quit,
}

type Proxy = EventLoopProxy<Ev>;
type Cache = Arc<Mutex<VoiceCache>>;

fn load_state(paths: &Paths, cache: &Cache) -> MenuState {
    let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
    MenuState::load_cached(paths, &mut c)
}

fn make_item(item: &Item, ids: &mut HashMap<MenuId, Action>) -> Box<dyn IsMenuItem> {
    match item {
        Item::Separator => Box::new(PredefinedMenuItem::separator()),
        Item::Entry(e) => {
            let (id, boxed): (MenuId, Box<dyn IsMenuItem>) = match e.checked {
                Some(c) => {
                    let i = CheckMenuItem::new(&e.label, e.enabled, c, None);
                    (i.id().clone(), Box::new(i))
                }
                None => {
                    let i = MenuItem::new(&e.label, e.enabled, None);
                    (i.id().clone(), Box::new(i))
                }
            };
            ids.insert(id, e.action.clone());
            boxed
        }
        Item::Submenu { label, items } => {
            let sub = Submenu::new(label, true);
            for child in items {
                let _ = sub.append(make_item(child, ids).as_ref());
            }
            Box::new(sub)
        }
    }
}

fn make_menu(model: &MenuModel) -> (Menu, HashMap<MenuId, Action>) {
    let mut ids = HashMap::new();
    let menu = Menu::new();
    for item in &model.items {
        let _ = menu.append(make_item(item, &mut ids).as_ref());
    }
    (menu, ids)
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
            ctl: &RealLaunchCtl,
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
/// item) and forward the state only when it differs.
fn spawn_poller(paths: Paths, cache: Cache, proxy: Proxy, mut last: MenuState) {
    std::thread::spawn(move || loop {
        std::thread::sleep(POLL);
        let now = load_state(&paths, &cache);
        if now != last {
            last = now.clone();
            if proxy.send_event(Ev::State(Box::new(now), false)).is_err() {
                return;
            }
        }
    });
}

fn fatal(e: &ClaudibleError) -> ! {
    eprintln!("Error: {}\n  Why: {}\n  Fix: {}", e.what, e.why, e.fix);
    std::process::exit(1);
}

fn build_tray(model: &MenuModel, menu: Menu) -> Result<TrayIcon> {
    TrayIconBuilder::new()
        .with_title(model.title)
        .with_tooltip(&model.tooltip)
        .with_menu(Box::new(menu))
        // Left click emits a click event (toggle mute); right click opens the menu.
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| {
            ClaudibleError::new(
                "Can't create the menu-bar icon",
                e.to_string(),
                "Run claudible from a logged-in desktop session",
            )
        })
}

/// Run the menu-bar app until Quit. With `selftest`, show the icon for about
/// two seconds and exit 0. Returns early (Ok) if another instance is running.
pub fn run(paths: &Paths, bin: &Path, selftest: bool) -> Result<()> {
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
        TrayIconEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(Ev::Tray(e));
        }));
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e| {
            let _ = p.send_event(Ev::Menu(e));
        })));
    }
    spawn_poller(paths.clone(), cache.clone(), proxy.clone(), initial.clone());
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
    let mut ids: HashMap<MenuId, Action> = HashMap::new();
    let mut current = initial;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                // The tray icon must be created on the main thread once the loop runs.
                let model = build(&current);
                let (menu, map) = make_menu(&model);
                ids = map;
                match build_tray(&model, menu) {
                    Ok(t) => tray = Some(t),
                    Err(e) => fatal(&e),
                }
            }
            Event::UserEvent(Ev::State(state, force)) => {
                if force || *state != current {
                    current = *state;
                    let model = build(&current);
                    let (menu, map) = make_menu(&model);
                    ids = map;
                    if let Some(t) = &tray {
                        t.set_title(Some(model.title));
                        let _ = t.set_tooltip(Some(&model.tooltip));
                        t.set_menu(Some(Box::new(menu)));
                    }
                }
            }
            Event::UserEvent(Ev::Tray(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            })) => dispatch(Action::ToggleMute, &paths, &bin, &proxy, &cache),
            Event::UserEvent(Ev::Menu(e)) => match ids.get(&e.id) {
                Some(Action::Quit) => *flow = ControlFlow::Exit,
                Some(a) => dispatch(a.clone(), &paths, &bin, &proxy, &cache),
                None => {}
            },
            Event::UserEvent(Ev::Quit) => *flow = ControlFlow::Exit,
            _ => {}
        }
    })
}
