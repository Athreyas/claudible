//! Throwaway prototype: menu-bar-only app with tray-icon + tao.
//! `tray-proto`            interactive: left click toggles 🔊/🔇, right click opens menu
//! `tray-proto --selftest` builds everything, mutates it programmatically, quits after ~2s
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

#[derive(Debug)]
enum Ev {
    Tray(TrayIconEvent),
    Menu(MenuEvent),
}

fn voice_items(sub: &Submenu, voices: &[&str], selected: usize) -> Vec<CheckMenuItem> {
    let items: Vec<CheckMenuItem> = voices
        .iter()
        .enumerate()
        .map(|(i, v)| CheckMenuItem::new(*v, true, i == selected, None))
        .collect();
    for it in &items {
        sub.append(it).unwrap();
    }
    items
}

fn main() {
    let selftest = std::env::args().any(|a| a == "--selftest");
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Accessory); // menu-bar-only: no Dock icon
    let proxy = event_loop.create_proxy();
    let p2 = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        let _ = proxy.send_event(Ev::Tray(e));
    }));
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
        let _ = p2.send_event(Ev::Menu(e));
    })));

    // Menu: Mute, Voice > (checkmarks), Speed > Engine >, Rebuild, Quit
    let menu = Menu::new();
    let mute = MenuItem::new("Mute voice", true, None);
    let voice_sub = Submenu::new("Voice", true);
    let mut voice_checks = voice_items(&voice_sub, &["af_heart", "af_bella", "am_adam"], 0);
    let speed_sub = Submenu::new("Speed", true);
    for s in ["Slow", "Normal", "Fast", "Faster"] {
        speed_sub.append(&CheckMenuItem::new(s, true, s == "Normal", None)).unwrap();
    }
    let rebuild = MenuItem::new("Rebuild voice list", true, None);
    let quit = MenuItem::new("Quit", true, None);
    menu.append_items(&[&mute, &voice_sub, &speed_sub, &PredefinedMenuItem::separator(), &rebuild, &quit]).unwrap();

    let mut tray = None;
    let mut muted = false;
    let start = Instant::now();
    let mut step = 0;

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(250));
        match event {
            Event::NewEvents(StartCause::Init) => {
                // tray icon must be created on the main thread once the loop is running
                tray = Some(
                    TrayIconBuilder::new()
                        .with_title("🔊")
                        .with_tooltip("claudible spike")
                        .with_menu(Box::new(menu.clone()))
                        .with_menu_on_left_click(false) // left click -> TrayIconEvent, right click -> menu
                        .build()
                        .expect("tray build"),
                );
                println!("tray built");
            }
            Event::UserEvent(Ev::Tray(TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. })) => {
                muted = !muted;
                tray.as_ref().unwrap().set_title(Some(if muted { "🔇" } else { "🔊" }));
                println!("left click -> muted={muted}");
            }
            Event::UserEvent(Ev::Menu(e)) => {
                if e.id == quit.id() {
                    *flow = ControlFlow::Exit;
                } else if e.id == rebuild.id() {
                    rebuild_voices(&voice_sub, &mut voice_checks);
                } else if let Some(i) = voice_checks.iter().position(|c| c.id() == &e.id) {
                    for (j, c) in voice_checks.iter().enumerate() {
                        c.set_checked(i == j); // radio behaviour is manual
                    }
                }
            }
            Event::MainEventsCleared if selftest => {
                // scripted run, one step per ~250ms tick
                let t = start.elapsed();
                if t > Duration::from_millis(400 * (step + 1)) {
                    step += 1;
                    match step {
                        1 => { tray.as_ref().unwrap().set_title(Some("🔇")); println!("title swapped to mute"); }
                        2 => { voice_checks[1].set_checked(true); voice_checks[0].set_checked(false); println!("checkmark moved"); }
                        3 => { rebuild_voices(&voice_sub, &mut voice_checks); println!("voice submenu rebuilt, {} items", voice_sub.items().len()); }
                        4 => { mute.set_text("Unmute voice"); println!("item text changed"); }
                        5 => { tray.as_ref().unwrap().set_menu(Some(Box::new(Menu::with_items(&[&quit]).unwrap()))); println!("whole menu replaced"); }
                        6 => { println!("selftest done"); *flow = ControlFlow::Exit; }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    });
}

fn rebuild_voices(sub: &Submenu, checks: &mut Vec<CheckMenuItem>) {
    while sub.remove_at(0).is_some() {}
    *checks = voice_items(sub, &["af_heart", "af_sky", "bf_emma", "bm_george"], 2);
}
