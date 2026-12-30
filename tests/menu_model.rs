use sezit::config::{EngineKind, ReadMode, Speed};
use sezit::menubar::actions::Action;
use sezit::menubar::actions::DownloadStatus;
use sezit::menubar::model::{build, same_shape, Item, MenuState};
use sezit::menubar::voices::{
    is_english_kokoro, is_novelty, kokoro_label, kokoro_split, parse_say_voices, KOKORO_ENGLISH,
    KOKORO_RECOMMENDED,
};
use sezit::shortcuts::Shortcuts;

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
    assert!(build(&s).entry("Mute").is_some());
    assert!(!build(&s).muted);
    s.muted = true;
    let m = build(&s);
    assert!(m.entry("Mute").is_none());
    assert_eq!(m.entry("Unmute").unwrap().action, Action::ToggleMute);
    assert!(m.muted);
    assert!(m.tooltip.contains("muted"));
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

const DOWNLOAD: &str = "Download Natural Voices (350 MB)";

#[test]
fn download_item_only_when_model_absent() {
    let mut s = state();
    let m = build(&s);
    let d = m.entry(DOWNLOAD).unwrap();
    assert!(d.enabled);
    assert_eq!(d.action, Action::DownloadKokoro);
    s.model_installed = true;
    assert!(build(&s).entry(DOWNLOAD).is_none());
}

#[test]
fn read_aloud_submenu_has_the_modes_and_the_code_notice() {
    let mut s = state();
    s.read_mode = ReadMode::Summary;
    let m = build(&s);
    let sub = m.submenu("Read Aloud").unwrap();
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
            "Final Answer",
            "Everything Since My Prompt",
            "Short Summary",
            "Announce Skipped Code"
        ]
    );
    assert_eq!(checked(sub), vec!["Short Summary", "Announce Skipped Code"]);
}

#[test]
fn system_voices_are_listed_with_the_chosen_one_up_front() {
    let mut s = state();
    s.say_voices = vec!["System Default".into(), "Samantha".into(), "Daniel".into()];
    s.say_voice = Some("Daniel".into());
    let m = build(&s);
    let sub = m.submenu("Voice").unwrap();
    assert_eq!(
        labels(sub),
        vec![
            DOWNLOAD,
            "System Default",
            "Daniel",
            "More System Voices >",
            "Play Sample"
        ]
    );
    assert_eq!(checked(sub), vec!["Daniel"]);
    assert_eq!(
        m.entry("Samantha").unwrap().action,
        Action::SetVoice(EngineKind::Say, "Samantha".into())
    );
    s.say_voice = None;
    assert_eq!(
        checked(build(&s).submenu("Voice").unwrap()),
        vec!["System Default"]
    );
}

#[test]
fn stop_is_dimmed_unless_a_reply_is_being_read() {
    let mut s = state();
    assert!(!build(&s).entry("Stop Reading").unwrap().enabled);
    s.speaking = true;
    assert!(build(&s).entry("Stop Reading").unwrap().enabled);
}

#[test]
fn everyday_changes_update_the_open_menu_in_place() {
    let base = build(&state()).items;
    let same = |f: &dyn Fn(&mut MenuState)| {
        let mut s = state();
        f(&mut s);
        same_shape(&base, &build(&s).items)
    };
    assert!(same(&|s| s.muted = true));
    assert!(same(&|s| s.speaking = true));
    assert!(same(&|s| s.last_reply_exists = true));
    assert!(same(&|s| s.speed = Speed::Faster));
    assert!(same(&|s| s.download = DownloadStatus::Running(40)));
    // Rows appear or a shortcut changes: needs a new menu.
    assert!(!same(&|s| s.update = Some("9.9.9".into())));
    assert!(!same(
        &|s| s.shortcuts = Shortcuts::from_config("ctrl+alt+x", "off", "off")
    ));
}

#[test]
fn labels_follow_apples_menu_style() {
    fn walk(items: &[Item], out: &mut Vec<String>) {
        for i in items {
            match i {
                Item::Entry(e) => out.push(e.label.clone()),
                Item::Header(l) => out.push(l.clone()),
                Item::Submenu { label, items } => {
                    out.push(label.clone());
                    walk(items, out);
                }
                Item::Separator => {}
            }
        }
    }
    let mut all = Vec::new();
    walk(&build(&state()).items, &mut all);
    for l in &all {
        for w in l.split_whitespace() {
            let small = ["at", "for", "espeak-ng"].contains(&w);
            assert!(
                small || !w.starts_with(|c: char| c.is_lowercase()),
                "not title case: {l}"
            );
        }
        // Only what opens a window to choose more in ends in an ellipsis.
        assert_eq!(l.ends_with('\u{2026}'), l == "Settings\u{2026}", "{l}");
    }
    assert_eq!(all.last().unwrap(), "Quit Sezit");
}

#[test]
fn repeat_disabled_without_last_reply() {
    let mut s = state();
    s.last_reply_exists = false;
    assert!(!build(&s).entry("Repeat Last Reply").unwrap().enabled);
    s.last_reply_exists = true;
    assert!(build(&s).entry("Repeat Last Reply").unwrap().enabled);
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
        m.entry("Stop Reading").unwrap().shortcut.as_deref(),
        Some("ctrl+alt+s")
    );
    assert_eq!(
        m.entry("Repeat Last Reply").unwrap().shortcut.as_deref(),
        Some("ctrl+alt+r")
    );
    assert_eq!(m.entry("Mute").unwrap().shortcut, None);
    assert_eq!(m.entry("Play Sample").unwrap().shortcut, None);
}

#[test]
fn selected_voice_stays_listed_even_when_filtered_out() {
    let mut s = state();
    s.say_voices = vec!["System Default".into(), "Daniel".into()];
    s.say_voice = Some("Zarvox".into());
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
            _ => None,
        })
        .collect()
}

#[test]
fn kokoro_without_model_offers_download_and_checks_the_voice_in_use() {
    let mut s = state();
    s.engine = EngineKind::Kokoro;
    s.say_voices = vec!["System Default".into(), "Daniel".into()];
    let m = build(&s);
    let voice = m.submenu("Voice").unwrap();
    assert_eq!(voice[0], Item::Header("Natural Voices (Kokoro)".into()));
    assert_eq!(labels(voice)[0], DOWNLOAD);
    // Replies are read with the system voice until the download is done.
    assert_eq!(checked(voice), vec!["System Default"]);
    assert!(m.tooltip.contains("not downloaded"));
}

#[test]
fn kokoro_installed_lists_recommended_first_then_more() {
    let mut s = state();
    s.engine = EngineKind::Kokoro;
    s.model_installed = true;
    s.kokoro_voices = KOKORO_ENGLISH.iter().map(|v| v.to_string()).collect();
    s.kokoro_voice = "bm_george".into();
    let m = build(&s);
    let voice = m.submenu("Voice").unwrap();
    let l = labels(voice);
    assert_eq!(l[0], "Heart (American Woman)");
    assert_eq!(l[KOKORO_RECOMMENDED.len()], "More Natural Voices >");
    assert_eq!(checked(voice), vec!["George (British Man)".to_string()]);
    assert_eq!(
        m.entry("Bella (American Woman)").unwrap().action,
        Action::SetVoice(EngineKind::Kokoro, "af_bella".into())
    );
    // Not recommended voices sit in the submenu, unless one is in use.
    let santa = "Santa (American Man)".to_string();
    assert!(m.entry(&santa).is_some());
    assert!(!l.contains(&santa));
    s.kokoro_voice = "am_santa".into();
    let m = build(&s);
    let voice = m.submenu("Voice").unwrap();
    assert_eq!(checked(voice), vec![santa]);
}

#[test]
fn kokoro_labels_and_split() {
    assert_eq!(kokoro_label("af_heart"), "Heart (American Woman)");
    assert_eq!(kokoro_label("bm_george"), "George (British Man)");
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
    let row = m.entry("Downloading Natural Voices\u{2026} 40%").unwrap();
    assert!(!row.enabled);
    assert!(m.entry(DOWNLOAD).is_none());
    s.download = DownloadStatus::Failed("no network".into());
    let m = build(&s);
    let retry = m.entry("Download Failed \u{2013} Try Again").unwrap();
    assert!(retry.enabled);
    assert_eq!(retry.action, Action::DownloadKokoro);
}

#[test]
fn update_row_tops_the_menu_and_tracks_the_job() {
    use sezit::menubar::actions::JobStatus;
    let mut s = state();
    assert!(!matches!(&build(&s).items[0], Item::Entry(e) if e.action == Action::Upgrade));
    s.update = Some("0.1.0-rc.4".into());
    let m = build(&s);
    match &m.items[0] {
        Item::Entry(e) => {
            assert!(e.label == "Update to Sezit 0.1.0-rc.4", "{}", e.label);
            assert_eq!(e.action, Action::Upgrade);
            assert!(e.enabled);
        }
        other => panic!("{other:?}"),
    }
    s.upgrade_job = JobStatus::Running;
    match &build(&s).items[0] {
        Item::Entry(e) => {
            assert!(!e.enabled && e.label.starts_with("Updating to Sezit 0.1.0-rc.4"))
        }
        other => panic!("{other:?}"),
    }
    s.upgrade_job = JobStatus::Failed("x".into());
    assert!(
        build(&s)
            .entry("Update Failed \u{2013} Try Again")
            .unwrap()
            .enabled
    );
}

#[test]
fn natural_voices_appear_only_once_espeak_works() {
    use sezit::menubar::actions::JobStatus;
    let mut s = state();
    s.engine = EngineKind::Kokoro;
    s.model_installed = true;
    s.kokoro_voices = KOKORO_ENGLISH.iter().map(|v| v.to_string()).collect();
    assert!(build(&s)
        .entry("Install espeak-ng for Natural Voices")
        .is_none());
    s.espeak_missing = true;
    let m = build(&s);
    let row = m.entry("Install espeak-ng for Natural Voices").unwrap();
    assert_eq!(row.action, Action::InstallEspeak);
    assert!(labels(m.submenu("Voice").unwrap())
        .contains(&"Install espeak-ng for Natural Voices".to_string()));
    assert!(m.tooltip.contains("espeak-ng"));
    let voice = labels(m.submenu("Voice").unwrap());
    assert!(!voice.contains(&"More Natural Voices >".to_string()));
    assert!(m
        .submenu("Voice")
        .unwrap()
        .iter()
        .any(|i| matches!(i, Item::Header(l) if l.contains("Is Still Your Choice"))));
    assert_eq!(s.engine, EngineKind::Kokoro, "the choice stays");
    // The same with a system voice, and before the voices are downloaded.
    s.engine = EngineKind::Say;
    s.model_installed = false;
    let m = build(&s);
    assert!(m.entry("Install espeak-ng for Natural Voices").is_some());
    assert!(m.entry("Download Natural Voices (350 MB)").is_none());
    s.model_installed = true;
    s.espeak_job = JobStatus::Running;
    assert!(
        !build(&s)
            .entry("Installing espeak-ng\u{2026}")
            .unwrap()
            .enabled
    );
    s.espeak_job = JobStatus::Idle;
    s.espeak_broken = true;
    let m = build(&s);
    let row = m.entry("Repair espeak-ng for Natural Voices").unwrap();
    assert_eq!(row.action, Action::InstallEspeak);
    s.no_brew = true;
    let m = build(&s);
    let row = m
        .entry("Get Homebrew to Install espeak-ng\u{2026}")
        .unwrap();
    assert_eq!(row.action, Action::GetHomebrew);
}

#[test]
fn settings_opens_with_the_usual_keys() {
    let m = build(&state());
    let e = m.entry("Settings\u{2026}").unwrap();
    assert_eq!(e.action, Action::Settings);
    assert_eq!(e.shortcut.as_deref(), Some("cmd+,"));
}

#[test]
fn an_app_that_cannot_upgrade_itself_points_to_settings() {
    let mut s = state();
    s.update = Some("9.9.9".into());
    let action = |s: &MenuState, label: &str| build(s).entry(label).unwrap().action.clone();
    assert_eq!(action(&s, "Update to Sezit 9.9.9"), Action::Upgrade);
    s.renewal = sezit::upgrade::Renewal::Download;
    assert_eq!(action(&s, "Sezit 9.9.9 Is Available"), Action::Settings);
}
