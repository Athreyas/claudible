mod common;
use claudible::config::{Config, EngineKind, ReadMode, Speed};
use claudible::menubar::actions::{
    apply, download_status, health, run, Action, ActionCtx, DownloadStatus, Health, Outcome,
};
use claudible::menubar::lock::{acquire, is_held};
use claudible::mute::is_muted;
use claudible::notify::display_script;
use claudible::paths::Paths;
use common::{FakeInstaller, FakeNotifier, FakeSpawner};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;

/// The download flag is process-wide; serialize the tests that download.
static DOWNLOAD_TESTS: Mutex<()> = Mutex::new(());

struct Rig {
    _d: tempfile::TempDir,
    p: Paths,
    sp: FakeSpawner,
    inst: FakeInstaller,
    no: FakeNotifier,
}

impl Rig {
    fn new() -> Rig {
        Rig::with(FakeInstaller::ok())
    }
    fn with(inst: FakeInstaller) -> Rig {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::under(d.path());
        Rig {
            _d: d,
            p,
            sp: FakeSpawner::default(),
            inst,
            no: FakeNotifier::default(),
        }
    }
    fn ctx(&self) -> ActionCtx<'_> {
        ActionCtx {
            bin: PathBuf::from("/opt/homebrew/bin/claudible"),
            spawner: &self.sp,
            installer: &self.inst,
            notifier: &self.no,
        }
    }
    fn apply(&self, a: Action) -> claudible::Result<Outcome> {
        apply(a, &self.p, &self.ctx())
    }
}

fn install_fake_model(p: &Paths) {
    std::fs::create_dir_all(&p.models_dir).unwrap();
    for f in &claudible::models::PINNED {
        let file = std::fs::File::create(p.models_dir.join(f.name)).unwrap();
        file.set_len(f.bytes).unwrap();
    }
    assert!(claudible::models::is_installed(p));
}

#[test]
fn apply_toggle_mute_flips_flag() {
    let r = Rig::new();
    assert_eq!(r.apply(Action::ToggleMute).unwrap(), Outcome::Muted(true));
    assert!(is_muted(&r.p));
    assert_eq!(r.apply(Action::ToggleMute).unwrap(), Outcome::Muted(false));
    assert!(!is_muted(&r.p));
}

#[test]
fn apply_repeat_last_spawns_repeat_child() {
    let r = Rig::new();
    r.apply(Action::RepeatLast).unwrap();
    r.apply(Action::TestVoice).unwrap();
    let calls = r.sp.calls.borrow();
    assert_eq!(calls[0].0, PathBuf::from("/opt/homebrew/bin/claudible"));
    assert_eq!(calls[0].1, vec!["repeat"]);
    assert_eq!(calls[1].1, vec!["say-test"]);
}

#[test]
fn apply_set_speed_persists_config() {
    let r = Rig::new();
    assert_eq!(
        r.apply(Action::SetSpeed(Speed::Faster)).unwrap(),
        Outcome::ConfigChanged
    );
    assert_eq!(Config::load(&r.p).unwrap().speed, Speed::Faster);
    r.apply(Action::SetReadMode(ReadMode::Summary)).unwrap();
    r.apply(Action::ToggleCodeNotice).unwrap();
    let c = Config::load(&r.p).unwrap();
    assert_eq!(c.read_mode, ReadMode::Summary);
    assert!(!c.code_notice);
    assert_eq!(c.speed, Speed::Faster);
    r.apply(Action::SetVoice(EngineKind::Say, "Daniel".into()))
        .unwrap();
    assert_eq!(Config::load(&r.p).unwrap().voice.as_deref(), Some("Daniel"));
    r.apply(Action::SetVoice(EngineKind::Say, "System Default".into()))
        .unwrap();
    assert_eq!(Config::load(&r.p).unwrap().voice, None);
}

#[test]
fn the_window_plays_a_voice_without_choosing_it() {
    let r = Rig::new();
    r.apply(Action::PlayVoice("Daniel".into())).unwrap();
    assert_eq!(
        r.sp.calls.borrow()[0].1,
        vec!["say-test", "--voice", "Daniel"]
    );
    assert_eq!(Config::load(&r.p).unwrap().voice, None);
}

#[test]
fn the_window_sets_what_the_command_line_sets() {
    let r = Rig::new();
    for (key, value) in [
        ("summary_sentences", "7"),
        ("check_updates", "false"),
        ("archive_dir", "/tmp/notes"),
        ("shortcut_mute", "shift+cmd+k"),
        ("shortcut_repeat", "off"),
    ] {
        r.apply(Action::Set(key, value.into())).unwrap();
        assert_eq!(Config::load(&r.p).unwrap().get(key).as_deref(), Some(value));
    }
    // Refused, and nothing changes.
    assert!(r
        .apply(Action::Set("shortcut_stop", "shift+cmd+k".into()))
        .is_err());
    r.apply(Action::ResetShortcuts).unwrap();
    let c = Config::load(&r.p).unwrap();
    let d = Config::default();
    assert_eq!(c.shortcut_stop, d.shortcut_stop);
    assert_eq!(c.shortcut_repeat, d.shortcut_repeat);
    assert_eq!(c.shortcut_mute, d.shortcut_mute);
    assert_eq!(c.summary_sentences, 7);
}

#[test]
fn connecting_adds_the_hooks_and_the_health_check_sees_them() {
    use claudible::doctor::connected;
    let r = Rig::new();
    assert!(!connected(&r.p.claude_settings));
    r.apply(Action::CheckHealth).unwrap();
    assert!(matches!(health(), Health::Bad(first, _) if first.contains("hook")));
    r.apply(Action::Connect).unwrap();
    assert!(connected(&r.p.claude_settings));
    assert_eq!(health(), Health::Unknown);
}

#[test]
fn choosing_a_voice_switches_to_its_engine() {
    let r = Rig::new();
    r.apply(Action::SetVoice(EngineKind::Kokoro, "am_adam".into()))
        .unwrap();
    let c = Config::load(&r.p).unwrap();
    assert_eq!(c.engine, EngineKind::Kokoro);
    assert_eq!(c.kokoro_voice, "am_adam");
    assert_eq!(c.voice, None, "the system voice is left alone");
    r.apply(Action::SetVoice(EngineKind::Say, "Daniel".into()))
        .unwrap();
    let c = Config::load(&r.p).unwrap();
    assert_eq!(c.engine, EngineKind::Say);
    assert_eq!(c.voice.as_deref(), Some("Daniel"));
    assert_eq!(c.kokoro_voice, "am_adam", "remembered for next time");
}

#[test]
fn download_switches_to_kokoro_only_once_the_voices_are_there() {
    let _g = DOWNLOAD_TESTS.lock().unwrap_or_else(|p| p.into_inner());
    let f = Rig::with(FakeInstaller::failing());
    f.apply(Action::DownloadKokoro).unwrap();
    assert_eq!(Config::load(&f.p).unwrap().engine, EngineKind::Say);
    let r = Rig::new();
    install_fake_model(&r.p);
    r.apply(Action::DownloadKokoro).unwrap();
    assert_eq!(Config::load(&r.p).unwrap().engine, EngineKind::Kokoro);
}

#[test]
fn apply_toggle_archive_creates_private_dir_and_warns() {
    let r = Rig::new();
    let dir = r.p.config_dir.parent().unwrap().join("transcripts-out");
    let c = Config {
        archive_dir: dir.clone(),
        ..Config::default()
    };
    c.save(&r.p).unwrap();
    assert_eq!(
        r.apply(Action::ToggleArchive).unwrap(),
        Outcome::ArchiveToggled(true)
    );
    assert!(Config::load(&r.p).unwrap().archive_enabled);
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let bodies = r.no.bodies();
    assert_eq!(bodies.len(), 1);
    assert!(bodies[0].contains("code and secrets"));
    // Disabling just flips the flag and does not warn again.
    assert_eq!(
        r.apply(Action::ToggleArchive).unwrap(),
        Outcome::ArchiveToggled(false)
    );
    assert!(!Config::load(&r.p).unwrap().archive_enabled);
    assert_eq!(r.no.bodies().len(), 1);
    assert!(dir.exists());
}

/// launchd's job is this very app: stopping it would quit the app before the
/// setting is saved, so the menu only writes or removes the file.
#[test]
fn apply_toggle_login_item_only_touches_the_file() {
    let r = Rig::new();
    let plist = r.p.launch_agents.join("com.claudible.menubar.plist");
    assert_eq!(
        r.apply(Action::ToggleLoginItem).unwrap(),
        Outcome::LoginItem(true)
    );
    let text = std::fs::read_to_string(&plist).unwrap();
    assert!(text.contains("<string>/opt/homebrew/bin/claudible</string>"));
    assert_eq!(
        r.apply(Action::ToggleLoginItem).unwrap(),
        Outcome::LoginItem(false)
    );
    assert!(!plist.exists());
}

#[test]
fn apply_download_kokoro_notifies_progress_and_failure() {
    let _g = DOWNLOAD_TESTS.lock().unwrap_or_else(|p| p.into_inner());
    let r = Rig::new();
    assert_eq!(
        r.apply(Action::DownloadKokoro).unwrap(),
        Outcome::DownloadFinished
    );
    assert_eq!(r.inst.calls.get(), 1);
    let bodies = r.no.bodies();
    assert!(bodies.first().unwrap().contains("Downloading"));
    assert!(bodies.iter().any(|b| b.contains("50%")));
    assert!(bodies.last().unwrap().contains("ready"));
    assert!(bodies.len() >= 4);

    let f = Rig::with(FakeInstaller::failing());
    assert_eq!(
        f.apply(Action::DownloadKokoro).unwrap(),
        Outcome::DownloadFailed
    );
    let last = f.no.bodies().pop().unwrap();
    assert!(last.contains("Can't download the Kokoro voice"));
    assert!(last.contains("no network"));
    assert!(last.contains("Check your network"));
}

#[test]
fn errors_surface_as_notification_text_log_and_menu_status() {
    let _g = DOWNLOAD_TESTS.lock().unwrap_or_else(|p| p.into_inner());
    let r = Rig::with(FakeInstaller::failing());
    let out = run(Action::DownloadKokoro, &r.p, &r.ctx());
    assert_eq!(out, Some(Outcome::DownloadFailed));
    let body = r.no.bodies().pop().unwrap();
    assert!(
        body.contains("Can't download the Kokoro voice"),
        "what: {body}"
    );
    assert!(body.contains("no network"), "why: {body}");
    assert!(body.contains("Check your network"), "fix: {body}");
    assert!(matches!(download_status(), DownloadStatus::Failed(_)));
    let log = std::fs::read_to_string(&r.p.log_file).unwrap();
    assert!(log.contains("Check your network"));
    // Every request records what was on disk, to explain "already downloaded" mysteries.
    assert!(log.contains("Kokoro download requested; found"), "{log}");
    assert!(log.contains("kokoro-v1.0.onnx: missing"), "{log}");
    // A later successful download clears the failure row.
    let ok = Rig::new();
    ok.apply(Action::DownloadKokoro).unwrap();
    assert_eq!(download_status(), DownloadStatus::Idle);
}

#[test]
fn apply_doctor_notifies() {
    let r = Rig::new();
    r.apply(Action::RunDoctor).unwrap();
    assert_eq!(r.no.bodies().len(), 1);
    assert_eq!(r.apply(Action::Quit).unwrap(), Outcome::Quit);
}

#[test]
fn notify_escapes_hostile_strings() {
    let s = display_script(
        "t\" & do shell script \"x",
        "a\\\"b\nc\r\td\u{7}e\" & (do shell script \"id\") & \"",
    );
    assert_eq!(s.lines().count(), 1);
    assert!(!s.chars().any(|c| c.is_control()));
    // Every double quote inside the strings is escaped; only the 4 delimiters are bare.
    let bare = s
        .char_indices()
        .filter(|(i, c)| *c == '"' && !s[..*i].ends_with('\\'))
        .count();
    assert_eq!(bare, 4, "{s}");
    assert!(s.starts_with("display notification \""));
    assert!(s.contains("\\\\\\\""));
}

#[test]
fn single_instance_lock_second_attempt_fails() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    assert!(!is_held(&p));
    let first = acquire(&p).unwrap().expect("first lock");
    assert!(p.state_dir.join("menubar.lock").exists());
    assert!(acquire(&p).unwrap().is_none());
    assert!(is_held(&p));
    drop(first);
    assert!(!is_held(&p));
    assert!(acquire(&p).unwrap().is_some());
}

#[test]
fn config_save_is_atomic_and_preserves_content() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let mut c = Config {
        speed: Speed::Fast,
        ..Config::defaults_for(&p)
    };
    c.save(&p).unwrap();
    let before = std::fs::read_to_string(&p.config_file).unwrap();
    c.speed = Speed::Slow;
    c.save(&p).unwrap();
    assert_eq!(Config::load(&p).unwrap(), c);
    let names: Vec<_> = std::fs::read_dir(&p.config_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["config.toml"], "no temp files left");
    // A failing save (read-only dir) leaves the previous file untouched.
    let after = std::fs::read_to_string(&p.config_file).unwrap();
    assert_ne!(before, after);
    if unsafe { libc::geteuid() } == 0 {
        return; // root ignores directory permissions
    }
    std::fs::set_permissions(&p.config_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    c.speed = Speed::Faster;
    let res = c.save(&p);
    std::fs::set_permissions(&p.config_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(res.is_err());
    assert_eq!(std::fs::read_to_string(&p.config_file).unwrap(), after);
}

#[test]
fn repeat_with_missing_last_reply_exits_zero_silently() {
    let d = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_claudible"))
        .arg("repeat")
        .env("CLAUDIBLE_HOME", d.path())
        .env_remove("CLAUDE_HOME")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    let p = Paths::under(d.path());
    std::fs::create_dir_all(&p.state_dir).unwrap();
    std::fs::write(&p.last_reply, "  \n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_claudible"))
        .arg("repeat")
        .env("CLAUDIBLE_HOME", d.path())
        .output()
        .unwrap();
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
}

#[test]
fn concurrent_config_updates_do_not_lose_changes() {
    use claudible::config::ReadMode;
    for _ in 0..20 {
        let r = Rig::new();
        let p = &r.p;
        std::thread::scope(|sc| {
            let acts: Vec<Action> = vec![
                Action::SetSpeed(Speed::Faster),
                Action::SetReadMode(ReadMode::Summary),
                Action::SetVoice(EngineKind::Say, "Daniel".into()),
                Action::ToggleArchive,
            ];
            for a in acts {
                sc.spawn(move || {
                    let sp = FakeSpawner::default();
                    let inst = FakeInstaller::ok();
                    let no = FakeNotifier::default();
                    let ctx = ActionCtx {
                        bin: PathBuf::from("/x/claudible"),
                        spawner: &sp,
                        installer: &inst,
                        notifier: &no,
                    };
                    for _ in 0..3 {
                        apply(a.clone(), p, &ctx).unwrap();
                    }
                });
            }
            // Boolean toggles: 2 threads x 2 toggles each = even count.
            for a in [Action::ToggleCodeNotice, Action::ToggleCodeNotice] {
                sc.spawn(move || {
                    let sp = FakeSpawner::default();
                    let inst = FakeInstaller::ok();
                    let no = FakeNotifier::default();
                    let ctx = ActionCtx {
                        bin: PathBuf::from("/x/claudible"),
                        spawner: &sp,
                        installer: &inst,
                        notifier: &no,
                    };
                    for _ in 0..2 {
                        apply(a.clone(), p, &ctx).unwrap();
                    }
                });
            }
        });
        let c = Config::load(&r.p).unwrap();
        assert_eq!(c.speed, Speed::Faster);
        assert_eq!(c.read_mode, ReadMode::Summary);
        assert_eq!(c.voice.as_deref(), Some("Daniel"));
        assert!(c.code_notice, "4 toggles must net to the default");
        let names: Vec<_> = std::fs::read_dir(&r.p.config_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["config.toml"]);
    }
}

struct PanickingInstaller;
impl claudible::models::ModelInstaller for PanickingInstaller {
    fn install(&self, _p: &Paths, _progress: &mut dyn FnMut(u64, u64)) -> claudible::Result<()> {
        panic!("installer exploded");
    }
}

#[test]
fn download_flag_is_cleared_after_panic() {
    let _g = DOWNLOAD_TESTS.lock().unwrap_or_else(|p| p.into_inner());
    let r = Rig::new();
    let no = FakeNotifier::default();
    let sp = FakeSpawner::default();
    let ctx = ActionCtx {
        bin: PathBuf::from("/x/claudible"),
        spawner: &sp,
        installer: &PanickingInstaller,
        notifier: &no,
    };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = apply(Action::DownloadKokoro, &r.p, &ctx);
    }));
    assert!(res.is_err());
    assert_eq!(
        r.apply(Action::DownloadKokoro).unwrap(),
        Outcome::DownloadFinished
    );
    assert!(r.no.bodies().iter().any(|b| b.contains("Downloading")));
}

#[test]
fn install_espeak_failure_is_reported_and_shown_in_menu() {
    use claudible::menubar::actions::{espeak_job, JobStatus};
    let r = Rig::new(); // the fake installer has no Homebrew
    assert!(run(Action::InstallEspeak, &r.p, &r.ctx()).is_none());
    assert!(matches!(espeak_job(), JobStatus::Failed(_)));
    assert!(r.no.bodies().iter().any(|b| b.contains("brew")));
}

#[test]
fn upgrade_runs_claudible_upgrade_and_announces_versions_once() {
    use claudible::menubar::actions::{
        set_update_available, update_available, upgrade_job, JobStatus,
    };
    let r = Rig::new();
    assert_eq!(r.apply(Action::Upgrade).unwrap(), Outcome::Spawned);
    assert_eq!(r.sp.calls.borrow()[0].1, vec!["upgrade"]);
    assert_eq!(upgrade_job(), JobStatus::Idle);
    assert!(set_update_available(Some("9.9.9".into())));
    assert!(
        !set_update_available(Some("9.9.9".into())),
        "same version is not announced twice"
    );
    assert_eq!(update_available().as_deref(), Some("9.9.9"));
    assert!(!set_update_available(None));
}
