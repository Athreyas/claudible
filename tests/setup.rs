mod common;
use claudible::config::{Config, EngineKind};
use claudible::paths::Paths;
use claudible::setup::{run_setup, run_setup_with};
use common::{FailingCtl, FakeCtl, FakeInstaller, Script};
use std::fs;
use std::path::Path;

const BIN: &str = "/opt/homebrew/bin/claudible";

fn settings_text(p: &Paths) -> String {
    fs::read_to_string(&p.claude_settings).unwrap()
}

#[test]
fn setup_default_path_installs_hooks_with_absolute_bin() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(0, vec![("menu-bar", false)]);
    let ctl = FakeCtl::default();
    run_setup(&s, &p, Path::new(BIN), &ctl).unwrap();
    let t = settings_text(&p);
    assert!(t.contains(&format!("{BIN} speak")));
    assert!(t.contains(&format!("{BIN} stop")));
    let cfg = Config::load(&p).unwrap();
    assert_eq!(cfg.engine, EngineKind::Say);
    assert!(!cfg.archive_enabled);
    assert!(ctl.calls.borrow().is_empty());
}

#[test]
#[allow(clippy::assertions_on_constants)]
fn setup_offers_login_item_now_that_menubar_exists() {
    assert!(claudible::setup::MENUBAR_AVAILABLE);
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(0, vec![]);
    let ctl = FakeCtl::default();
    run_setup(&s, &p, Path::new(BIN), &ctl).unwrap();
    assert!(s.questions().iter().any(|l| l.contains("menu-bar")));
    assert!(ctl
        .calls
        .borrow()
        .iter()
        .any(|c| c.starts_with("bootstrap ")));
    assert!(claudible::login_item::is_enabled(&p.launch_agents));
}

#[test]
fn setup_login_item_failure_is_non_fatal_and_config_saved() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(1, vec![("may contain code and secrets", true)]);
    run_setup_with(
        &s,
        &p,
        Path::new(BIN),
        &FailingCtl,
        true,
        &FakeInstaller::ok(),
    )
    .unwrap();
    let cfg = Config::load(&p).unwrap();
    assert_eq!(cfg.engine, EngineKind::Kokoro);
    assert!(cfg.archive_enabled);
    assert!(s
        .questions()
        .iter()
        .any(|l| l.starts_with("info:") && l.contains("no GUI session")));
}

#[test]
fn setup_declined_foreign_removal_warns_about_double_reading() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    with_speak_py(&p);
    let s = Script::new(0, vec![("other speaker", false)]);
    run_setup(&s, &p, Path::new(BIN), &FakeCtl::default()).unwrap();
    assert!(s
        .questions()
        .iter()
        .any(|l| l.starts_with("info:") && l.contains("twice") && l.contains("doctor")));
}

#[test]
fn setup_engine_choice_defaults_to_configured_engine() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let fake = FakeInstaller::ok();
    run_setup_with(
        &Script::new(1, vec![]),
        &p,
        Path::new(BIN),
        &FakeCtl::default(),
        false,
        &fake,
    )
    .unwrap();
    let s = Script::new(1, vec![]);
    run_setup_with(&s, &p, Path::new(BIN), &FakeCtl::default(), false, &fake).unwrap();
    assert!(s
        .questions()
        .iter()
        .any(|l| l.starts_with("choose:") && l.ends_with("default=1")));
}

#[test]
fn setup_does_not_chmod_preexisting_archive_dir() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let cfg = Config {
        archive_dir: d.path().join("mine"),
        ..Config::default()
    };
    fs::create_dir_all(&cfg.archive_dir).unwrap();
    fs::set_permissions(&cfg.archive_dir, fs::Permissions::from_mode(0o755)).unwrap();
    cfg.save(&p).unwrap();
    let s = Script::new(0, vec![("may contain code and secrets", true)]);
    run_setup(&s, &p, Path::new(BIN), &FakeCtl::default()).unwrap();
    assert_eq!(
        fs::metadata(&cfg.archive_dir).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn setup_offers_engine_choice_say_or_kokoro() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(1, vec![]);
    let fake = FakeInstaller::ok();
    run_setup_with(&s, &p, Path::new(BIN), &FakeCtl::default(), false, &fake).unwrap();
    assert_eq!(Config::load(&p).unwrap().engine, EngineKind::Kokoro);
    let q = s.questions();
    assert!(q.iter().any(|l| l.starts_with("choose:")
        && l.contains("System voice (instant, no download)")
        && l.contains("Kokoro voice (higher quality, one-time download of about 350 MB)")));
}

#[test]
fn setup_migrates_mute_flag_from_claude_dot_mute() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    fs::create_dir_all(&p.claude_dir).unwrap();
    fs::write(p.claude_dir.join(".mute"), b"").unwrap();
    run_setup(
        &Script::new(0, vec![]),
        &p,
        Path::new(BIN),
        &FakeCtl::default(),
    )
    .unwrap();
    assert!(p.mute_flag.exists());
    assert!(p.claude_dir.join(".mute").exists());
}

fn with_speak_py(p: &Paths) {
    fs::create_dir_all(&p.claude_dir).unwrap();
    fs::write(
        &p.claude_settings,
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"python3 /Users/x/.claude/hooks/speak.py"}]}]}}"#,
    )
    .unwrap();
}

#[test]
fn setup_removes_speak_py_hooks_only_on_consent() {
    // consent
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    with_speak_py(&p);
    let s = Script::new(0, vec![]);
    run_setup(&s, &p, Path::new(BIN), &FakeCtl::default()).unwrap();
    assert!(!settings_text(&p).contains("speak.py"));
    assert!(s.questions().iter().any(|l| l.contains("speak.py")));
    // decline
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    with_speak_py(&p);
    let s = Script::new(0, vec![("other speaker", false)]);
    run_setup(&s, &p, Path::new(BIN), &FakeCtl::default()).unwrap();
    assert!(settings_text(&p).contains("speak.py"));
    assert!(settings_text(&p).contains(&format!("{BIN} speak")));
}

#[test]
fn setup_is_rerunnable() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    run_setup(
        &Script::new(0, vec![]),
        &p,
        Path::new(BIN),
        &FakeCtl::default(),
    )
    .unwrap();
    let first = settings_text(&p);
    run_setup(
        &Script::new(0, vec![]),
        &p,
        Path::new(BIN),
        &FakeCtl::default(),
    )
    .unwrap();
    assert_eq!(first, settings_text(&p));
    assert_eq!(first.matches(&format!("{BIN} speak")).count(), 1);
}

#[test]
fn setup_asks_about_transcript_archive_with_secrets_warning() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(0, vec![("may contain code and secrets", true)]);
    run_setup(&s, &p, Path::new(BIN), &FakeCtl::default()).unwrap();
    assert!(s
        .questions()
        .iter()
        .any(|l| l.starts_with("confirm:") && l.contains("may contain code and secrets")));
    let cfg = Config::load(&p).unwrap();
    assert!(cfg.archive_enabled);
    assert!(cfg.archive_dir.is_dir());
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&cfg.archive_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn stable_bin_path_prefers_prefix_symlink_over_cellar() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    let cellar_bin = root.join("Cellar/claudible/0.1.0/bin");
    fs::create_dir_all(&cellar_bin).unwrap();
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::write(cellar_bin.join("claudible"), b"x").unwrap();
    symlink(
        "../Cellar/claudible/0.1.0/bin/claudible",
        root.join("bin/claudible"),
    )
    .unwrap();
    let real = cellar_bin.join("claudible");
    assert_eq!(
        claudible::setup::stable_bin_path(&real),
        root.join("bin/claudible")
    );
    // symlink pointing elsewhere: fall back to the real path
    fs::remove_file(root.join("bin/claudible")).unwrap();
    fs::write(root.join("bin/claudible"), b"other").unwrap();
    assert_eq!(claudible::setup::stable_bin_path(&real), real);
    // not in a Cellar: canonical path
    let plain = root.join("bin/claudible");
    assert_eq!(claudible::setup::stable_bin_path(&plain), plain);
}

fn kokoro_setup(
    confirms: Vec<(&'static str, bool)>,
    inst: &FakeInstaller,
) -> (Script, Paths, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(1, confirms);
    run_setup_with(&s, &p, Path::new(BIN), &FakeCtl::default(), false, inst).unwrap();
    (s, p, d)
}

#[test]
fn setup_kokoro_choice_offers_download_and_installs() {
    let inst = FakeInstaller::ok();
    let (s, p, _d) = kokoro_setup(vec![("Download the Kokoro voice now", true)], &inst);
    assert_eq!(inst.calls.get(), 1);
    assert!(s.questions().iter().any(|l| l.starts_with("confirm:")
        && l.contains("Download the Kokoro voice now (about 350 MB)?")));
    assert!(s
        .questions()
        .iter()
        .any(|l| l.starts_with("info:") && l.contains("50%")));
    assert_eq!(Config::load(&p).unwrap().engine, EngineKind::Kokoro);
}

#[test]
fn setup_kokoro_download_failure_is_non_fatal_and_config_saved() {
    let inst = FakeInstaller::failing();
    let (s, p, _d) = kokoro_setup(vec![("Download the Kokoro voice now", true)], &inst);
    assert_eq!(inst.calls.get(), 1);
    assert_eq!(Config::load(&p).unwrap().engine, EngineKind::Kokoro);
    assert!(s.questions().iter().any(|l| l.starts_with("info:")
        && l.contains("no network")
        && l.contains("Check your network")
        && l.contains("claudible kokoro install")));
}

#[test]
fn setup_kokoro_declined_download_prints_retry_command() {
    let inst = FakeInstaller::ok();
    let (s, p, _d) = kokoro_setup(vec![("Download the Kokoro voice now", false)], &inst);
    assert_eq!(inst.calls.get(), 0);
    assert_eq!(Config::load(&p).unwrap().engine, EngineKind::Kokoro);
    assert!(s
        .questions()
        .iter()
        .any(|l| l.starts_with("info:") && l.contains("claudible kokoro install")));
}

#[test]
fn setup_say_choice_never_offers_download() {
    let inst = FakeInstaller::ok();
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let s = Script::new(0, vec![]);
    run_setup_with(&s, &p, Path::new(BIN), &FakeCtl::default(), false, &inst).unwrap();
    assert_eq!(inst.calls.get(), 0);
    assert!(!s
        .questions()
        .iter()
        .any(|l| l.contains("Download the Kokoro")));
}

#[test]
fn setup_archive_dir_failure_is_non_fatal_and_config_saved() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    // archive_dir lives under a regular file, so it can never be created.
    let blocker = d.path().join("blocker");
    fs::write(&blocker, b"x").unwrap();
    let cfg = Config {
        archive_dir: blocker.join("transcripts"),
        ..Config::default()
    };
    cfg.save(&p).unwrap();
    let s = Script::new(1, vec![("may contain code and secrets", true)]);
    run_setup_with(
        &s,
        &p,
        Path::new(BIN),
        &FakeCtl::default(),
        false,
        &FakeInstaller::ok(),
    )
    .unwrap();
    let saved = Config::load(&p).unwrap();
    assert_eq!(saved.engine, EngineKind::Kokoro, "engine choice was lost");
    assert!(!saved.archive_enabled);
    assert!(s.questions().iter().any(|l| l.starts_with("info:")
        && l.contains("Warning")
        && l.contains("transcript")
        && l.contains("claudible config set archive_dir")));
    assert!(settings_text(&p).contains("claudible speak"));
}

/// A prompter nobody answers, as in a script or a pipe.
struct Nobody;
impl claudible::prompt::Prompter for Nobody {
    fn confirm(&self, _: &str, _: bool) -> bool {
        false
    }
    fn answer(&self, _: &str, _: bool) -> Option<bool> {
        None
    }
    fn choose(&self, _: &str, _: &[&str], default: usize) -> usize {
        default
    }
    fn info(&self, _: &str) {}
}

#[test]
fn setup_again_keeps_or_changes_what_was_chosen() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let ctl = FakeCtl::default();
    let secrets = "may contain code and secrets";
    let state = || {
        (
            Config::load(&p).unwrap().archive_enabled,
            claudible::login_item::is_enabled(&p.launch_agents),
        )
    };
    run_setup(
        &Script::new(0, vec![(secrets, true)]),
        &p,
        Path::new(BIN),
        &ctl,
    )
    .unwrap();
    assert_eq!(state(), (true, true));
    // Pressing Return on every question changes nothing.
    run_setup(&Script::new(0, vec![]), &p, Path::new(BIN), &ctl).unwrap();
    assert_eq!(state(), (true, true));
    // Nor does running it where nobody can answer.
    run_setup(&Nobody, &p, Path::new(BIN), &ctl).unwrap();
    assert_eq!(state(), (true, true));
    // No means off.
    let no = Script::new(0, vec![(secrets, false), ("menu-bar", false)]);
    run_setup(&no, &p, Path::new(BIN), &ctl).unwrap();
    assert_eq!(state(), (false, false));
    // And off is now what Return keeps.
    run_setup(&Script::new(0, vec![]), &p, Path::new(BIN), &ctl).unwrap();
    assert_eq!(state(), (false, false));
}

#[test]
fn setup_again_does_not_mute() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    fs::create_dir_all(&p.claude_dir).unwrap();
    fs::write(p.claude_dir.join(".mute"), b"").unwrap();
    let ctl = FakeCtl::default();
    run_setup(&Script::new(0, vec![]), &p, Path::new(BIN), &ctl).unwrap();
    claudible::mute::set_muted(&p, false).unwrap();
    run_setup(&Script::new(0, vec![]), &p, Path::new(BIN), &ctl).unwrap();
    assert!(!p.mute_flag.exists());
}

#[test]
fn setup_checks_settings_before_downloading() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    fs::create_dir_all(&p.claude_dir).unwrap();
    fs::write(&p.claude_settings, "{ not json").unwrap();
    let inst = FakeInstaller::ok();
    let s = Script::new(1, vec![]);
    let r = run_setup_with(&s, &p, Path::new(BIN), &FakeCtl::default(), true, &inst);
    assert!(r.is_err());
    assert_eq!(inst.calls.get(), 0);
    assert_eq!(settings_text(&p), "{ not json");
}
