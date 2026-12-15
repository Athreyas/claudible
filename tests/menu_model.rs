use claudible::config::{EngineKind, ReadMode, Speed};
use claudible::menubar::actions::Action;
use claudible::menubar::actions::DownloadStatus;
use claudible::menubar::model::{build, Item, MenuState};
use claudible::menubar::voices::{
    is_english_kokoro, is_novelty, kokoro_label, kokoro_split, parse_say_voices, KOKORO_ENGLISH,
    KOKORO_RECOMMENDED,
};
use claudible::shortcuts::Shortcuts;

fn state() -> MenuState {
    MenuState::default()
}

fn checked(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Entry(e) if e.checked == Some(true) => Some(e.label.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn label_is_unmute_when_muted() {
    let mut s = state();
    assert!(build(&s).entry("Mute voice").is_some());
    assert_eq!(build(&s).title, "\u{1F50A}");
    s.muted = true;
    let m = build(&s);
    assert!(m.entry("Mute voice").is_none());
    assert_eq!(m.entry("Unmute voice").unwrap().action, Action::ToggleMute);
    assert_eq!(m.title, "\u{1F507}");
    assert!(m.tooltip.to_lowercase().contains("muted"));
}

#[test]
fn speed_submenu_checks_current() {
    let mut s = state();
    s.speed = Speed::Fast;
    let m = build(&s);
    let sub = m.submenu("Speed").unwrap();
    assert_eq!(checked(sub), vec!["Fast"]);
    let labels: Vec<_> = sub
        .iter()
        .filter_map(|i| match i {
            Item::Entry(e) => Some((e.label.as_str(), e.action.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        labels,
        vec![
            ("Slow", Action::SetSpeed(Speed::Slow)),
            ("Normal", Action::SetSpeed(Speed::Normal)),
            ("Fast", Action::SetSpeed(Speed::Fast)),
            ("Faster", Action::SetSpeed(Speed::Faster)),
        ]
    );
}

#[test]
fn download_item_only_when_model_absent() {
    let mut s = state();
    s.model_installed = false;
    let m = build(&s);
    let d = m.entry("Download Kokoro voice\u{2026}").unwrap();
    assert!(d.enabled);
    assert_eq!(d.action, Action::DownloadKokoro);
    s.model_installed = true;
    assert!(build(&s).entry("Download Kokoro voice\u{2026}").is_none());
}

#[test]
fn engine_kokoro_always_selectable() {
    let mut s = state();
    s.model_installed = false;
    let k = build(&s).entry("Kokoro voice").unwrap().clone();
    assert!(
        k.enabled,
        "never greyed out: clicking it starts the download"
    );
    assert_eq!(k.action, Action::SetEngine(EngineKind::Kokoro));
    s.model_installed = true;
    s.engine = EngineKind::Kokoro;
    let m = build(&s);
    assert!(m.entry("Kokoro voice").unwrap().enabled);
    assert_eq!(checked(m.submenu("Engine").unwrap()), vec!["Kokoro voice"]);
    s.engine = EngineKind::Say;
    assert_eq!(
        checked(build(&s).submenu("Engine").unwrap()),
        vec!["System voice"]
    );
}

#[test]
fn read_mode_submenu_has_three_options() {
    let mut s = state();
    s.read_mode = ReadMode::Summary;
    let m = build(&s);
    let sub = m.submenu("Read").unwrap();
    let labels: Vec<_> = sub
        .iter()
        .filter_map(|i| match i {
            Item::Entry(e) => Some(e.label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        labels,
        vec![
            "Final answer",
            "Everything since my prompt",
            "Short summary"
        ]
    );
    assert_eq!(checked(sub), vec!["Short summary"]);
}

#[test]
fn voice_submenu_lists_say_voices_for_say_engine() {
    let mut s = state();
    s.voices = vec!["System default".into(), "Samantha".into(), "Daniel".into()];
    s.selected_voice = Some("Daniel".into());
    let m = build(&s);
    let sub = m.submenu("Voice").unwrap();
    assert_eq!(sub.len(), 3);
    assert_eq!(checked(sub), vec!["Daniel"]);
    assert_eq!(
        m.entry("Samantha").unwrap().action,
        Action::SetVoice("Samantha".into())
    );
    s.selected_voice = None;
    assert_eq!(
        checked(build(&s).submenu("Voice").unwrap()),
        vec!["System default"]
    );
}

#[test]
fn repeat_disabled_without_last_reply() {
    let mut s = state();
    s.last_reply_exists = false;
    assert!(!build(&s).entry("Repeat last reply").unwrap().enabled);
    s.last_reply_exists = true;
    assert!(build(&s).entry("Repeat last reply").unwrap().enabled);
}

#[test]
fn parse_say_voices_filters_english_and_handles_odd_lines() {
    let out = "Albert              en_US    # Hello! My name is Albert.\n\
Eddy (English (US)) en_US    # Hi # there\n\
Amelie              fr_CA    # Bonjour\n\
Daniel              en_GB    # Hello\n\
garbage line without hash\n\
\n\
   \n\
Broken              # no locale\n\
Albert              en_US    # duplicate\n\
Fred                en-US    # dashed\n";
    assert_eq!(
        parse_say_voices(out),
        vec!["Albert", "Eddy (English (US))", "Daniel", "Fred"]
    );
    assert!(parse_say_voices("").is_empty());
}

#[test]
fn menu_state_equality_prevents_rebuilds() {
    let a = state();
    let mut b = state();
    assert_eq!(a, b);
    b.speed = Speed::Faster;
    assert_ne!(a, b);
    let mut c = state();
    c.last_reply_exists = true;
    assert_ne!(a, c);
    assert_eq!(build(&a), build(&state()));
}

#[test]
fn shortcuts_show_on_mute_stop_and_repeat_only() {
    let mut s = state();
    s.shortcuts = Shortcuts::from_config("ctrl+alt+s", "ctrl+alt+r", "off");
    let m = build(&s);
    assert_eq!(
        m.entry("Stop current reading").unwrap().shortcut.as_deref(),
        Some("ctrl+alt+s")
    );
    assert_eq!(
        m.entry("Repeat last reply").unwrap().shortcut.as_deref(),
        Some("ctrl+alt+r")
    );
    assert_eq!(m.entry("Mute voice").unwrap().shortcut, None);
    assert_eq!(m.entry("Test voice").unwrap().shortcut, None);
}

#[test]
fn selected_voice_stays_listed_even_when_filtered_out() {
    let mut s = state();
    s.voices = vec!["System default".into(), "Daniel".into()];
    s.selected_voice = Some("Zarvox".into());
    let m = build(&s);
    assert_eq!(
        checked(m.submenu("Voice").unwrap()),
        vec!["Zarvox".to_string()]
    );
}

#[test]
fn voice_filters() {
    assert!(is_novelty("Bubbles") && is_novelty("Zarvox"));
    assert!(!is_novelty("Daniel") && !is_novelty("Samantha (English (US))"));
    assert!(is_english_kokoro("af_heart") && is_english_kokoro("bm_george"));
    assert!(!is_english_kokoro("jf_alpha") && !is_english_kokoro("zf_xiaobei"));
}

fn labels(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Entry(e) => Some(e.label.clone()),
            Item::Submenu { label, .. } => Some(format!("{label} >")),
            Item::Separator => None,
        })
        .collect()
}

#[test]
fn kokoro_without_model_offers_download_and_previews_voices() {
    let mut s = state();
    s.engine = EngineKind::Kokoro;
    s.model_installed = false;
    s.selected_voice = Some("af_heart".into());
    let m = build(&s);
    let voice = m.submenu("Voice").unwrap();
    match &voice[0] {
        Item::Entry(e) => {
            assert!(e.label.starts_with("Download Kokoro voice"));
            assert_eq!(e.action, Action::DownloadKokoro);
            assert!(e.enabled);
        }
        other => panic!("{other:?}"),
    }
    assert!(labels(voice).contains(&"Heart (American woman)".to_string()));
    assert!(m.tooltip.contains("not downloaded"));
}

#[test]
fn kokoro_installed_lists_recommended_first_then_more() {
    let mut s = state();
    s.engine = EngineKind::Kokoro;
    s.model_installed = true;
    s.voices = KOKORO_ENGLISH.iter().map(|v| v.to_string()).collect();
    s.selected_voice = Some("bm_george".into());
    let m = build(&s);
    let voice = m.submenu("Voice").unwrap();
    let l = labels(voice);
    assert_eq!(l[0], "Heart (American woman)");
    assert_eq!(l.last().unwrap(), "More voices >");
    assert_eq!(checked(voice), vec!["George (British man)".to_string()]);
    assert_eq!(
        m.entry("Bella (American woman)").unwrap().action,
        Action::SetVoice("af_bella".into())
    );
    // Not recommended voices sit in the "More voices" submenu.
    assert!(m.entry("Santa (American man)").is_some());
    assert!(!l.contains(&"Santa (American man)".to_string()));
}

#[test]
fn kokoro_labels_and_split() {
    assert_eq!(kokoro_label("af_heart"), "Heart (American woman)");
    assert_eq!(kokoro_label("bm_george"), "George (British man)");
    assert_eq!(kokoro_label("jf_alpha"), "jf_alpha");
    assert_eq!(kokoro_label("weird"), "weird");
    let all: Vec<String> = KOKORO_ENGLISH.iter().map(|v| v.to_string()).collect();
    let (rec, rest) = kokoro_split(&all);
    assert_eq!(rec, KOKORO_RECOMMENDED.map(String::from).to_vec());
    assert_eq!(rec.len() + rest.len(), KOKORO_ENGLISH.len());
    assert!(KOKORO_RECOMMENDED
        .iter()
        .all(|r| KOKORO_ENGLISH.contains(r)));
}

#[test]
fn download_row_shows_progress_and_retry() {
    let mut s = state();
    s.model_installed = false;
    s.download = DownloadStatus::Running(40);
    let m = build(&s);
    let row = m.entry("Downloading Kokoro voice\u{2026} 40%").unwrap();
    assert!(!row.enabled);
    assert!(m.entry("Download Kokoro voice\u{2026}").is_none());
    s.download = DownloadStatus::Failed("no network".into());
    let m = build(&s);
    let retry = m
        .entry("Kokoro download failed \u{2013} Try again")
        .unwrap();
    assert!(retry.enabled);
    assert_eq!(retry.action, Action::DownloadKokoro);
}

#[test]
fn update_row_tops_the_menu_and_tracks_the_job() {
    use claudible::menubar::actions::JobStatus;
    let mut s = state();
    assert!(!matches!(&build(&s).items[0], Item::Entry(e) if e.action == Action::Upgrade));
    s.update = Some("0.1.0-rc.4".into());
    let m = build(&s);
    match &m.items[0] {
        Item::Entry(e) => {
            assert!(
                e.label.contains("0.1.0-rc.4") && e.label.contains("Install"),
                "{}",
                e.label
            );
            assert_eq!(e.action, Action::Upgrade);
            assert!(e.enabled);
        }
        other => panic!("{other:?}"),
    }
    s.upgrade_job = JobStatus::Running;
    match &build(&s).items[0] {
        Item::Entry(e) => assert!(!e.enabled && e.label.starts_with("Updating to 0.1.0-rc.4")),
        other => panic!("{other:?}"),
    }
    s.upgrade_job = JobStatus::Failed("x".into());
    assert!(
        build(&s)
            .entry("Update failed \u{2013} Try again")
            .unwrap()
            .enabled
    );
}

#[test]
fn espeak_row_when_kokoro_ready_but_espeak_missing() {
    use claudible::menubar::actions::JobStatus;
    let mut s = state();
    s.engine = EngineKind::Kokoro;
    s.model_installed = true;
    s.voices = KOKORO_ENGLISH.iter().map(|v| v.to_string()).collect();
    assert!(build(&s)
        .entry("Install espeak-ng (Kokoro needs it)\u{2026}")
        .is_none());
    s.espeak_missing = true;
    let m = build(&s);
    let row = m
        .entry("Install espeak-ng (Kokoro needs it)\u{2026}")
        .unwrap();
    assert_eq!(row.action, Action::InstallEspeak);
    assert!(labels(m.submenu("Engine").unwrap())
        .contains(&"Install espeak-ng (Kokoro needs it)\u{2026}".to_string()));
    assert!(m.tooltip.contains("espeak-ng"));
    s.espeak_job = JobStatus::Running;
    assert!(
        !build(&s)
            .entry("Installing espeak-ng\u{2026}")
            .unwrap()
            .enabled
    );
}
