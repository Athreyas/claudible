//! espeak-ng missing, broken and working, on stand-in programs. The real ones
//! are never run.
use sezit::config::{Config, EngineKind};
use sezit::engine::kokoro::phonemize::{first_working, Espeak};
use sezit::paths::Paths;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn program(path: &Path, script: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, PermissionsExt::from_mode(0o755)).unwrap();
    path.to_path_buf()
}

const WORKS: &str = "cat >/dev/null; echo d\u{251}g";

#[test]
fn the_first_copy_that_works_is_used() {
    let d = tempfile::tempdir().unwrap();
    // What a copy that can't find its data does: nothing, and no error.
    let silent = program(&d.path().join("a/espeak-ng"), "cat >/dev/null");
    let fails = program(&d.path().join("b/espeak-ng"), "exit 6");
    let works = program(&d.path().join("c/espeak-ng"), WORKS);
    assert_eq!(first_working(vec![]), Espeak::Missing);
    assert_eq!(
        first_working(vec![silent.clone(), fails.clone(), works.clone()]),
        Espeak::Ready(works)
    );
    assert!(matches!(
        first_working(vec![silent.clone(), fails]),
        Espeak::Broken(p, why) if p == silent && why.contains("no sounds")
    ));
    // Repaired: noticed at once.
    fs::remove_file(&silent).unwrap();
    program(&silent, WORKS);
    assert_eq!(first_working(vec![silent.clone()]), Espeak::Ready(silent));
}

struct Mac {
    dir: tempfile::TempDir,
    tools: PathBuf,
}

impl Mac {
    fn new() -> Mac {
        let dir = tempfile::tempdir().unwrap();
        let tools = dir.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        let paths = Paths::under(dir.path());
        let mut cfg = Config::defaults_for(&paths);
        cfg.engine = EngineKind::Kokoro;
        cfg.save(&paths).unwrap();
        Mac { dir, tools }
    }

    /// Homebrew that puts a working espeak-ng beside itself, whatever is there.
    fn add_brew(&self) {
        program(
            &self.tools.join("brew"),
            r#"echo "$@" >>"$0.calls"
cp "$0.espeak" "$(dirname "$0")/espeak-ng""#,
        );
        program(&self.tools.join("brew.espeak"), WORKS);
    }

    fn run(&self, args: &[&str]) -> String {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sezit"));
        cmd.args(args)
            .env("SEZIT_HOME", self.dir.path())
            .env("HOME", self.dir.path())
            .env("SEZIT_TEST_TOOLS", &self.tools);
        let out = cmd.output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    }
}

#[test]
fn doctor_tells_missing_broken_and_working_apart() {
    let mac = Mac::new();
    let out = mac.run(&["doctor"]);
    assert!(out.contains("\u{2717} espeak-ng found"), "{out}");
    assert!(out.contains("https://brew.sh"), "{out}");
    mac.add_brew();
    let out = mac.run(&["doctor"]);
    assert!(!out.contains("https://brew.sh"), "{out}");
    assert!(out.contains("Run `brew install espeak-ng`"), "{out}");
    program(&mac.tools.join("espeak-ng"), "exit 6");
    let out = mac.run(&["doctor"]);
    assert!(out.contains("\u{2717} espeak-ng works ("), "{out}");
    program(&mac.tools.join("espeak-ng"), WORKS);
    let out = mac.run(&["doctor"]);
    assert!(out.contains("\u{2713} espeak-ng works ("), "{out}");
    // Nobody was there to say yes, so Homebrew never ran.
    assert!(!mac.tools.join("brew.calls").exists());
}

#[test]
fn installing_checks_that_the_result_works() {
    use sezit::deps::{brew_verb, install_espeak};
    let d = tempfile::tempdir().unwrap();
    let brew = program(&d.path().join("bin/brew"), "exit 1");
    assert_eq!(brew_verb(&brew), "install");
    let e = install_espeak(&brew, None).unwrap_err();
    assert!(e.why.contains("exited"), "{e}");
    // Homebrew has it and it still doesn't work: only a new copy will do.
    fs::create_dir_all(d.path().join("Cellar/espeak-ng")).unwrap();
    assert_eq!(brew_verb(&brew), "reinstall");
}

#[test]
fn settings_that_cannot_be_used_go_back_to_their_defaults() {
    let d = tempfile::tempdir().unwrap();
    let paths = Paths::under(d.path());
    assert!(Config::repair(&paths).unwrap().is_empty());
    assert!(!paths.config_file.exists(), "nothing to repair");

    fs::create_dir_all(&paths.config_dir).unwrap();
    let old =
        "engine = \"piper\"\nspeed = \"fast\"\ncode_notice = maybe\nkokoro_voice = \"bf_emma\"\n";
    fs::write(&paths.config_file, old).unwrap();
    let changed = Config::repair(&paths).unwrap();
    assert_eq!(changed.len(), 2, "{changed:?}");
    let cfg = Config::load(&paths).unwrap();
    assert_eq!(cfg.engine, EngineKind::Say);
    assert_eq!(cfg.speed, sezit::config::Speed::Fast);
    assert_eq!(cfg.kokoro_voice, "bf_emma");
    assert_eq!(
        fs::read_to_string(paths.config_file.with_extension("toml.broken")).unwrap(),
        old
    );
    assert!(Config::repair(&paths).unwrap().is_empty(), "done once");
}

#[test]
fn connecting_points_everything_to_this_copy() {
    use sezit::{doctor, heard, hooks, login_item};
    let d = tempfile::tempdir().unwrap();
    let paths = Paths::under(d.path());
    let cargo = program(&d.path().join(".cargo/bin/sezit"), "");
    let app = program(&d.path().join("Sezit.app/Contents/MacOS/sezit"), "");
    for (one, other) in [(&cargo, &app), (&app, &cargo)] {
        doctor::connect(&paths, one, &common::FakeCtl::default()).unwrap();
        login_item::add(&paths.launch_agents, one).unwrap();
        doctor::connect(&paths, other, &common::FakeCtl::default()).unwrap();
        heard::record(&paths, heard::Outcome::Read);
        doctor::connect(&paths, other, &common::FakeCtl::default()).unwrap();
        assert!(heard::last(&paths).is_some(), "nothing new, nothing lost");
        let theirs = hooks::our_programs(&paths.claude_settings);
        assert_eq!(theirs, vec![other.clone(), other.clone()]);
        let plist = login_item::plist_path(&paths.launch_agents, login_item::LABEL);
        let text = fs::read_to_string(plist).unwrap();
        assert!(text.contains(&*other.to_string_lossy()), "{text}");
        assert!(!text.contains(&*one.to_string_lossy()), "{text}");
    }
}

mod common;
