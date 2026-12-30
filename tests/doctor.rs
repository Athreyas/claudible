mod common;
use common::FakeCtl;
use sezit::doctor::doctor;
use sezit::hooks;
use sezit::paths::Paths;
use sezit::uninstall::run_uninstall;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const BIN: &str = "/opt/homebrew/bin/sezit";

fn find<'a>(cs: &'a [sezit::doctor::Check], needle: &str) -> &'a sezit::doctor::Check {
    cs.iter()
        .find(|c| c.name.contains(needle))
        .unwrap_or_else(|| panic!("no check containing {needle}"))
}

#[test]
fn doctor_flags_missing_hook_with_fix() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let cs = doctor(&p);
    let c = find(&cs, "Stop hook");
    assert!(!c.ok);
    assert!(c.fix.as_deref().unwrap().contains("sezit setup"));
    assert!(!find(&cs, "UserPromptSubmit hook").ok);
    hooks::install(&p.claude_settings, Path::new(BIN)).unwrap();
    let cs = doctor(&p);
    assert!(find(&cs, "Stop hook").ok);
    assert!(find(&cs, "UserPromptSubmit hook").ok);
}

#[test]
fn doctor_flags_unwritable_settings_with_chmod_fix() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    hooks::install(&p.claude_settings, Path::new(BIN)).unwrap();
    fs::set_permissions(&p.claude_settings, fs::Permissions::from_mode(0o444)).unwrap();
    let cs = doctor(&p);
    let c = find(&cs, "settings.json writable");
    assert!(!c.ok);
    let fix = c.fix.as_deref().unwrap();
    assert!(fix.contains("chmod u+w"));
    assert!(fix.contains(&p.claude_settings.display().to_string()));
}

#[test]
fn doctor_reports_invalid_settings_json_without_panic() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    fs::create_dir_all(&p.claude_dir).unwrap();
    fs::write(&p.claude_settings, "{ not json").unwrap();
    let cs = doctor(&p);
    let c = find(&cs, "Stop hook");
    assert!(!c.ok);
    assert!(c.fix.is_some());
}

fn full_install(p: &Paths) {
    hooks::install(&p.claude_settings, Path::new(BIN)).unwrap();
    for f in [&p.mute_flag, &p.log_file, &p.last_reply, &p.config_file] {
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, b"x").unwrap();
    }
    fs::create_dir_all(&p.models_dir).unwrap();
    fs::write(p.models_dir.join("kokoro.onnx"), b"m").unwrap();
}

#[test]
fn uninstall_removes_hooks_login_item_state() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    full_install(&p);
    let ctl = FakeCtl::default();
    sezit::login_item::enable(&p.launch_agents, Path::new(BIN), &ctl).unwrap();
    let state = &p.state_dir;
    let archive = state.join("archive");
    fs::create_dir_all(&archive).unwrap();
    for f in [
        state.join("menubar.lock"),
        state.join("speaking.lock"),
        state.join("download.lock"),
        state.join("kokoro-1-0.wav"),
        archive.join("abc.json"),
        archive.join("abc.json.corrupt"),
        sezit::log::old_log(&p),
        p.config_file.with_extension("toml.broken"),
    ] {
        fs::write(f, b"").unwrap();
    }
    // unrelated agent must survive
    fs::write(p.launch_agents.join("com.example.unrelated.plist"), b"x").unwrap();
    run_uninstall(&p, false, false, &ctl).unwrap();
    let t = fs::read_to_string(&p.claude_settings).unwrap();
    assert!(!t.contains("sezit"));
    assert!(!sezit::login_item::is_enabled(&p.launch_agents));
    assert!(!p.config_file.exists() && !p.mute_flag.exists());
    assert!(!p.config_file.parent().unwrap().exists());
    assert!(!p.log_file.exists() && !p.last_reply.exists());
    assert!(p.models_dir.join("kokoro.onnx").exists());
    assert!(!sezit::log::old_log(&p).exists());
    let left: Vec<_> = fs::read_dir(state)
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    assert!(
        left.iter().all(|f| p.models_dir.starts_with(f)),
        "left behind: {left:?}"
    );
    assert!(p.launch_agents.join("com.example.unrelated.plist").exists());
}

#[test]
fn uninstall_purge_removes_models() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    full_install(&p);
    run_uninstall(&p, true, false, &FakeCtl::default()).unwrap();
    assert!(!p.models_dir.exists());
}

#[test]
fn uninstall_never_deletes_archive_dir() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    full_install(&p);
    // archive nested under the config dir must still survive
    let archive = p.config_dir.join("transcripts");
    fs::create_dir_all(&archive).unwrap();
    fs::write(archive.join("a.md"), b"secret").unwrap();
    fs::write(
        &p.config_file,
        format!("archive_dir = \"{}\"\n", archive.display()),
    )
    .unwrap();
    run_uninstall(&p, true, false, &FakeCtl::default()).unwrap();
    assert!(archive.join("a.md").exists());
}

#[test]
fn uninstall_continues_after_hooks_error() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    full_install(&p);
    let ctl = FakeCtl::default();
    sezit::login_item::enable(&p.launch_agents, Path::new(BIN), &ctl).unwrap();
    fs::write(&p.claude_settings, "{ not json").unwrap();
    let err = run_uninstall(&p, false, false, &ctl).unwrap_err();
    let all = format!("{} {} {}", err.what, err.why, err.fix);
    assert!(all.contains("settings.json"));
    assert!(!sezit::login_item::is_enabled(&p.launch_agents));
    assert!(!p.config_file.exists() && !p.mute_flag.exists());
}

#[test]
fn uninstall_restore_backup_without_backup_still_does_other_steps() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    full_install(&p);
    fs::remove_file(format!("{}.sezit-bak", p.claude_settings.display())).ok();
    let ctl = FakeCtl::default();
    sezit::login_item::enable(&p.launch_agents, Path::new(BIN), &ctl).unwrap();
    let err = run_uninstall(&p, false, true, &ctl).unwrap_err();
    assert!(format!("{} {}", err.what, err.why).contains("backup"));
    assert!(!sezit::login_item::is_enabled(&p.launch_agents));
    assert!(!p.config_file.exists());
}

#[test]
fn doctor_kokoro_model_check_needs_exact_sizes_and_exact_fix() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let cfg = sezit::config::Config {
        engine: sezit::config::EngineKind::Kokoro,
        ..Default::default()
    };
    cfg.save(&p).unwrap();
    fs::create_dir_all(&p.models_dir).unwrap();
    fs::write(p.models_dir.join("kokoro.onnx"), b"m").unwrap();
    let cs = doctor(&p);
    let c = find(&cs, "Kokoro model");
    assert!(!c.ok);
    assert_eq!(c.fix.as_deref(), Some("run: sezit kokoro install"));
}

#[test]
fn doctor_reports_a_moved_program_and_a_broken_config() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    hooks::install(&p.claude_settings, Path::new("/nonexistent/sezit")).unwrap();
    fs::create_dir_all(&p.config_dir).unwrap();
    fs::write(&p.config_file, "speed = \n").unwrap();
    sezit::mute::set_muted(&p, true).unwrap();
    let cs = doctor(&p);
    let c = find(&cs, "program that is gone");
    assert!(!c.ok && c.fix.as_deref().unwrap().contains("sezit setup"));
    assert!(!find(&cs, "Settings file readable").ok);
    assert!(find(&cs, "Muted").ok);
    // A copy that is there raises nothing.
    hooks::install(&p.claude_settings, Path::new(env!("CARGO_BIN_EXE_sezit"))).unwrap();
    assert!(!doctor(&p).iter().any(|c| c.name.contains("gone")));
}
