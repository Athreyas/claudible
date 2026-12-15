//! Guard: nothing resolves or touches the real home when a test-style `Paths`
//! is in use. Single test, because it mutates process environment variables.
mod common;
use claudible::config::Config;
use claudible::menubar::actions::{apply, Action, ActionCtx, Outcome};
use claudible::paths::Paths;
use claudible::setup::run_setup_with;
use common::{FakeCtl, FakeInstaller, FakeNotifier, FakeSpawner, Script};
use std::path::{Path, PathBuf};

const BIN: &str = "/opt/homebrew/bin/claudible";

fn assert_empty(dir: &Path) {
    let names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(names.is_empty(), "{} was touched: {names:?}", dir.display());
}

fn toggle_archive(p: &Paths) {
    let (ctl, sp, inst, no) = (
        FakeCtl::default(),
        FakeSpawner::default(),
        FakeInstaller::ok(),
        FakeNotifier::default(),
    );
    let ctx = ActionCtx {
        bin: PathBuf::from(BIN),
        ctl: &ctl,
        spawner: &sp,
        installer: &inst,
        notifier: &no,
    };
    assert_eq!(
        apply(Action::ToggleArchive, p, &ctx).unwrap(),
        Outcome::ArchiveToggled(true)
    );
}

fn run_setup_yes_to_archive(p: &Paths) {
    let s = Script::new(1, vec![("may contain code and secrets", true)]);
    run_setup_with(
        &s,
        p,
        Path::new(BIN),
        &FakeCtl::default(),
        true,
        &FakeInstaller::ok(),
    )
    .unwrap();
}

#[test]
fn nothing_touches_the_real_home() {
    let fake_real = tempfile::tempdir().unwrap();
    let claudible_home = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", fake_real.path());
    std::env::set_var("CLAUDIBLE_HOME", claudible_home.path());
    std::env::remove_var("CLAUDE_HOME");
    let archive = claudible_home
        .path()
        .join("Documents/claudible/transcripts");

    // 1. Environment-resolved paths: setup (yes to archive), then the menu
    //    toggle with the archive_dir left unconfigured.
    let p = Paths::from_env();
    assert_eq!(p.home, claudible_home.path());
    run_setup_yes_to_archive(&p);
    assert!(archive.is_dir(), "archive not under CLAUDIBLE_HOME");
    std::fs::remove_file(&p.config_file).unwrap();
    std::fs::remove_dir(&archive).unwrap();
    toggle_archive(&p);
    assert!(archive.is_dir());
    assert_empty(fake_real.path());

    // 2. A test-style Paths while the environment still points at a "real"
    //    home (CLAUDIBLE_HOME unset: the old code fell through to $HOME).
    std::env::remove_var("CLAUDIBLE_HOME");
    let other = tempfile::tempdir().unwrap();
    let q = Paths::under(other.path());
    run_setup_yes_to_archive(&q);
    std::fs::remove_file(&q.config_file).unwrap();
    // A partial hand-written file must not pull in the real home either.
    std::fs::create_dir_all(&q.config_dir).unwrap();
    std::fs::write(&q.config_file, "speed = \"slow\"\n").unwrap();
    assert_eq!(
        Config::load(&q).unwrap().archive_dir,
        other.path().join("Documents/claudible/transcripts")
    );
    toggle_archive(&q);
    assert!(other
        .path()
        .join("Documents/claudible/transcripts")
        .is_dir());
    assert_empty(fake_real.path());

    // 3. Empty env values count as unset.
    std::env::set_var("CLAUDIBLE_HOME", "");
    assert_eq!(Paths::from_env().home, fake_real.path());
    std::env::set_var("HOME", "");
    assert_eq!(Paths::from_env().home, Path::new("/"));
}
