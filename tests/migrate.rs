//! Moving over from Claudible, this app's name up to 0.1.0-rc.4.
mod common;
use common::{FakeCtl, FakeInstaller, Script};
use serde_json::{json, Value};
use sezit::config::{Config, ReadMode};
use sezit::paths::Paths;
use sezit::prompt::Prompter;
use sezit::{doctor, hooks, login_item, migrate, setup, uninstall};
use std::fs;
use std::path::{Path, PathBuf};

const BIN: &str = "/Users/a/.cargo/bin/sezit";
const OLD_BIN: &str = "/Users/a/.cargo/bin/claudible";

/// Nobody at the terminal.
struct Nobody;
impl Prompter for Nobody {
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

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn before() -> Value {
    json!({"model": "opus", "hooks": {"Stop": [{"hooks": [
        {"type": "command", "command": "/usr/bin/true"}]}]}})
}

fn with_hooks(bin: &str) -> Value {
    let mut v = before();
    let hook = |sub: &str, t: u64| json!({"hooks": [{"type": "command", "command": format!("{bin} {sub}"), "timeout": t}]});
    v["hooks"]["Stop"]
        .as_array_mut()
        .unwrap()
        .push(hook("speak", 10));
    v["hooks"]["UserPromptSubmit"] = json!([hook("stop", 5)]);
    v
}

/// What `claudible setup` (0.1.0-rc.4) and some use leave behind.
fn claudible_install(p: &Paths) -> PathBuf {
    let h = &p.home;
    put(&p.claude_settings, &with_hooks(OLD_BIN).to_string());
    let bak = p.claude_dir.join("settings.json.claudible-bak");
    put(&bak, &before().to_string());
    put(
        &h.join(".config/claudible/config.toml"),
        &format!(
            "engine = \"kokoro\"\nspeed = \"fast\"\nread_mode = \"summary\"\nkokoro_voice = \"bm_george\"\narchive_enabled = true\narchive_dir = \"{}\"\n",
            h.join("Documents/claudible/transcripts").display()
        ),
    );
    put(&h.join(".config/claudible/muted"), "");
    let state = h.join(".local/state/claudible");
    put(&state.join("last.txt"), "The last reply.");
    put(&state.join("claudible.log"), "[1] old\n");
    put(&state.join("speaking.lock"), "");
    put(&state.join("menubar.lock"), "");
    put(&state.join("archive/abc.json"), "{}");
    let models = h.join(".local/share/claudible/models");
    put(&models.join("kokoro-v1.0.onnx"), "model");
    put(&models.join("voices-v1.0.bin"), "voices");
    put(
        &h.join("Library/LaunchAgents/com.claudible.menubar.plist"),
        "<plist/>",
    );
    put(&h.join("Documents/claudible/transcripts/p/1.md"), "Hello");
    bak
}

fn run(p: &Paths, who: &dyn Prompter, ctl: &FakeCtl) {
    setup::run_setup_with(who, p, Path::new(BIN), ctl, true, &FakeInstaller::ok()).unwrap();
}

/// Every file whose path still has the old name in it, except transcripts.
fn old_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let path = e.path();
        if path.ends_with("Documents") {
            continue;
        }
        if e.file_name().to_string_lossy().contains("claudible") {
            out.push(path.clone());
        }
        if path.is_dir() {
            old_files(&path, out);
        }
    }
}

#[test]
fn everything_of_claudibles_moves_over() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let bak = claudible_install(&p);
    let ctl = FakeCtl::default();
    run(&p, &Nobody, &ctl);

    assert_eq!(read(&p.claude_settings), with_hooks(BIN));
    assert!(!bak.exists());
    let new_bak = hooks::backup_path(&p.claude_settings, "sezit");
    assert_eq!(read(&new_bak), before());

    let cfg = Config::load(&p).unwrap();
    assert_eq!(cfg.speed, sezit::config::Speed::Fast);
    assert_eq!(cfg.read_mode, ReadMode::Summary);
    assert_eq!(cfg.kokoro_voice, "bm_george");
    assert!(cfg.archive_enabled);
    assert_eq!(
        cfg.archive_dir,
        d.path().join("Documents/claudible/transcripts")
    );
    assert!(d
        .path()
        .join("Documents/claudible/transcripts/p/1.md")
        .exists());
    assert!(p.mute_flag.exists(), "muted stays muted");
    assert_eq!(
        fs::read_to_string(&p.last_reply).unwrap(),
        "The last reply."
    );
    assert!(p.state_dir.join("archive/abc.json").exists());
    for f in ["kokoro-v1.0.onnx", "voices-v1.0.bin"] {
        assert!(p.models_dir.join(f).exists(), "{f}");
    }

    // The old login item is stopped for good, and the new one started.
    assert!(login_item::is_enabled(&p.launch_agents));
    let calls = ctl.calls.borrow().join("\n");
    assert!(calls.contains("bootout com.claudible.menubar"), "{calls}");
    assert!(calls.contains("com.sezit.menubar.plist"), "{calls}");

    let mut left = Vec::new();
    old_files(d.path(), &mut left);
    assert!(left.is_empty(), "{left:?}");
    assert!(!migrate::is_needed(&p));
}

#[test]
fn setup_again_after_moving_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    claudible_install(&p);
    run(&p, &Nobody, &FakeCtl::default());
    let settings = fs::read(&p.claude_settings).unwrap();
    let config = fs::read(&p.config_file).unwrap();
    let ctl = FakeCtl::default();
    run(&p, &Nobody, &ctl);
    assert_eq!(fs::read(&p.claude_settings).unwrap(), settings);
    assert_eq!(fs::read(&p.config_file).unwrap(), config);
    assert!(ctl.calls.borrow().is_empty());
}

#[test]
fn uninstall_after_moving_leaves_claude_as_it_was_before_claudible() {
    for restore in [false, true] {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::under(d.path());
        claudible_install(&p);
        run(&p, &Nobody, &FakeCtl::default());
        uninstall::run_uninstall(&p, true, restore, &FakeCtl::default()).unwrap();
        assert_eq!(read(&p.claude_settings), before(), "restore: {restore}");
        assert!(!p.launch_agents.join("com.sezit.menubar.plist").exists());
    }
}

#[test]
fn a_person_can_turn_the_login_item_off_while_moving() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    claudible_install(&p);
    let s = Script::new(0, vec![("menu-bar", false)]);
    run(&p, &s, &FakeCtl::default());
    assert!(!login_item::is_enabled(&p.launch_agents));
    let said = s.questions().join("\n");
    assert!(said.contains("Moved your settings and voices"), "{said}");
    assert!(said.contains("cargo uninstall claudible"), "{said}");
}

#[test]
fn settings_already_chosen_here_win() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let mine = Config {
        read_mode: ReadMode::Everything,
        ..Config::defaults_for(&p)
    };
    mine.save(&p).unwrap();
    claudible_install(&p);
    run(&p, &Nobody, &FakeCtl::default());
    let cfg = Config::load(&p).unwrap();
    assert_eq!(cfg.read_mode, ReadMode::Everything);
}

#[test]
fn hooks_of_both_become_one_of_each() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let mut v = with_hooks(OLD_BIN);
    for (event, sub, t) in [("Stop", "speak", 10), ("UserPromptSubmit", "stop", 5)] {
        v["hooks"][event].as_array_mut().unwrap().push(
            json!({"hooks": [{"type": "command", "command": format!("{BIN} {sub}"), "timeout": t}]}),
        );
    }
    put(&p.claude_settings, &v.to_string());
    let r = hooks::install(&p.claude_settings, Path::new(BIN)).unwrap();
    assert!(r.took_over);
    assert_eq!(read(&p.claude_settings), with_hooks(BIN));
}

#[test]
fn no_backup_is_made_with_claudibles_hooks_in_it() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    put(&p.claude_settings, &with_hooks(OLD_BIN).to_string());
    let r = hooks::install(&p.claude_settings, Path::new(BIN)).unwrap();
    assert_eq!(r.backup, None);
    assert!(!hooks::backup_path(&p.claude_settings, "sezit").exists());
}

#[test]
fn transcripts_stay_together_when_the_settings_name_no_folder() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    claudible_install(&p);
    put(
        &d.path().join(".config/claudible/config.toml"),
        "speed = \"slow\"\n",
    );
    run(&p, &Nobody, &FakeCtl::default());
    assert_eq!(
        Config::load(&p).unwrap().archive_dir,
        d.path().join("Documents/claudible/transcripts")
    );
}

#[test]
fn doctor_says_when_claudible_is_still_in_place() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let flagged = |p: &Paths| {
        doctor::doctor(p)
            .iter()
            .any(|c| !c.ok && c.name.contains("Claudible"))
    };
    assert!(!flagged(&p));
    claudible_install(&p);
    assert!(flagged(&p));
    run(&p, &Nobody, &FakeCtl::default());
    assert!(!flagged(&p));
}
