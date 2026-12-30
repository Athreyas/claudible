use serde_json::Value;
use sezit::hooks::*;
use std::fs;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/settings")
            .join(name),
    )
    .unwrap()
}

fn setup(name: &str) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.json");
    fs::write(&p, fixture(name)).unwrap();
    (d, p)
}

fn bin() -> PathBuf {
    PathBuf::from("/opt/homebrew/bin/sezit")
}

fn bak(p: &Path) -> PathBuf {
    PathBuf::from(format!("{}.sezit-bak", p.display()))
}

fn val(p: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn install_creates_missing_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.json");
    let r = install(&p, &bin()).unwrap();
    assert_eq!(r.added.len(), 2);
    assert!(r.backup.is_none());
    assert!(!bak(&p).exists());
    let text = fs::read_to_string(&p).unwrap();
    assert!(text.ends_with("}\n"));
    let v: Value = serde_json::from_str(&text).unwrap();
    let stop = &v["hooks"]["Stop"][0]["hooks"][0];
    assert_eq!(stop["command"], "/opt/homebrew/bin/sezit speak");
    assert_eq!(stop["timeout"], 10);
    assert_eq!(stop["type"], "command");
    let ups = &v["hooks"]["UserPromptSubmit"][0]["hooks"][0];
    assert_eq!(ups["command"], "/opt/homebrew/bin/sezit stop");
    assert_eq!(ups["timeout"], 5);
}

#[test]
fn install_preserves_existing_hooks_and_key_order() {
    let (_d, p) = setup("plain.json");
    let orig: Value = serde_json::from_str(&fixture("plain.json")).unwrap();
    install(&p, &bin()).unwrap();
    let new = val(&p);
    let keys: Vec<_> = new.as_object().unwrap().keys().cloned().collect();
    assert_eq!(keys, ["model", "permissions", "hooks", "env"]);
    let hk: Vec<_> = new["hooks"].as_object().unwrap().keys().cloned().collect();
    assert_eq!(hk, ["PreToolUse", "Stop", "UserPromptSubmit"]);
    assert_eq!(new["hooks"]["PreToolUse"], orig["hooks"]["PreToolUse"]);
    assert_eq!(new["hooks"]["Stop"][0], orig["hooks"]["Stop"][0]);
    assert_eq!(
        serde_json::to_string(&new["hooks"]["Stop"][0]).unwrap(),
        serde_json::to_string(&orig["hooks"]["Stop"][0]).unwrap()
    );
    assert_eq!(new["hooks"]["Stop"].as_array().unwrap().len(), 2);
    assert_eq!(new["permissions"], orig["permissions"]);
}

#[test]
fn install_is_idempotent() {
    let (_d, p) = setup("plain.json");
    install(&p, &bin()).unwrap();
    let first = fs::read(&p).unwrap();
    let r = install(&p, &bin()).unwrap();
    assert!(r.added.is_empty());
    assert_eq!(r.already_present.len(), 2);
    assert_eq!(fs::read(&p).unwrap(), first);
}

#[test]
fn install_appends_in_existing_shape() {
    for name in ["plain.json", "multi_groups.json"] {
        let (_d, p) = setup(name);
        let orig = val(&p);
        install(&p, &bin()).unwrap();
        let new = val(&p);
        let o = orig["hooks"]["Stop"].as_array().unwrap();
        let n = new["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(n.len(), o.len() + 1);
        assert_eq!(&n[..o.len()], &o[..]);
        let last = n.last().unwrap();
        assert!(last.get("matcher").is_none());
        assert_eq!(last["hooks"].as_array().unwrap().len(), 1);
        assert_eq!(last["hooks"][0]["command"], "/opt/homebrew/bin/sezit speak");
    }
    let (_d, p) = setup("no_hooks.json");
    install(&p, &bin()).unwrap();
    let keys: Vec<_> = val(&p).as_object().unwrap().keys().cloned().collect();
    assert_eq!(keys, ["theme", "permissions", "hooks"]);
}

#[test]
fn invalid_json_errors_and_file_untouched() {
    let (d, p) = setup("plain.json");
    for content in [
        "{ not json".to_string(),
        fixture("with_comments.json"),
        fixture("array_top.json"),
        fixture("hooks_wrong_type.json"),
        fixture("event_wrong_type.json"),
    ] {
        fs::write(&p, &content).unwrap();
        let e = install(&p, &bin()).unwrap_err();
        assert!(!e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty());
        assert_eq!(fs::read_to_string(&p).unwrap(), content);
        assert!(!bak(&p).exists());
        let e = uninstall(&p, false);
        assert!(e.is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), content);
    }
    fs::write(&p, "{ nope").unwrap();
    assert!(find_foreign_speakers(&p).is_err());
    let names: Vec<_> = fs::read_dir(d.path()).unwrap().collect();
    assert_eq!(names.len(), 1, "no stray temp files");
}

#[test]
fn backup_written_once_as_sezit_bak() {
    let (_d, p) = setup("plain.json");
    let r = install(&p, &bin()).unwrap();
    assert_eq!(r.backup, Some(bak(&p)));
    assert_eq!(fs::read_to_string(bak(&p)).unwrap(), fixture("plain.json"));
    // user changes file, installs again with a new binary after uninstall
    uninstall(&p, false).unwrap();
    fs::write(&p, "{\"model\": \"sonnet\"}\n").unwrap();
    let r = install(&p, &bin()).unwrap();
    assert_eq!(r.backup, Some(bak(&p)));
    assert_eq!(fs::read_to_string(bak(&p)).unwrap(), fixture("plain.json"));
}

#[test]
fn install_then_uninstall_is_semantically_identical() {
    for name in ["plain.json", "multi_groups.json", "no_hooks.json"] {
        let (_d, p) = setup(name);
        install(&p, &bin()).unwrap();
        uninstall(&p, false).unwrap();
        let orig: Value = serde_json::from_str(&fixture(name)).unwrap();
        let now = val(&p);
        assert_eq!(orig, now, "{name}");
        assert_eq!(orig.to_string(), now.to_string(), "{name}");
    }
}

#[test]
fn restore_backup_is_byte_identical() {
    let (_d, p) = setup("multi_groups.json");
    install(&p, &bin()).unwrap();
    assert_ne!(
        fs::read_to_string(&p).unwrap(),
        fixture("multi_groups.json")
    );
    uninstall(&p, true).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        fixture("multi_groups.json")
    );
    assert!(bak(&p).exists());
}

#[test]
fn uninstall_without_backup_when_restore_requested_errors() {
    let (_d, p) = setup("plain.json");
    let e = uninstall(&p, true).unwrap_err();
    assert!(!e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty());
    assert_eq!(fs::read_to_string(&p).unwrap(), fixture("plain.json"));
}

#[test]
fn uninstall_missing_file_is_ok() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.json");
    uninstall(&p, false).unwrap();
    assert!(!p.exists());
}

#[test]
fn is_ours_requires_exe_name_sezit_and_speak_or_stop() {
    assert!(is_ours("/opt/homebrew/bin/sezit speak"));
    assert!(is_ours("sezit stop"));
    assert!(is_ours("'/Users/me/my dir/sezit' stop"));
    assert!(is_ours("\"/Users/me/my dir/sezit\" speak"));
    assert!(!is_ours("sezit-other speak"));
    assert!(!is_ours("/usr/bin/python3 speak.py"));
    assert!(!is_ours("sezit speak extra"));
    assert!(!is_ours("sezit"));
    assert!(!is_ours("sezit mute"));
    assert!(!is_ours("/x/notsezit speak"));
    assert!(!is_ours(""));
    assert!(!is_ours("sezit speak; rm -rf /"));
}

#[test]
fn install_quotes_paths_with_spaces() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.json");
    install(&p, Path::new("/Users/me/my dir/sezit")).unwrap();
    let v = val(&p);
    let c = v["hooks"]["Stop"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert_eq!(c, "'/Users/me/my dir/sezit' speak");
    assert!(is_ours(c));
}

#[test]
fn find_foreign_speakers_detects_speak_py() {
    let (_d, p) = setup("owner_like.json");
    let refs = find_foreign_speakers(&p).unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0].event, "Stop");
    assert_eq!((refs[0].group_index, refs[0].hook_index), (0, 0));
    assert!(refs[0].command.contains("speak.py"));
    assert_eq!(refs[1].event, "UserPromptSubmit");
    assert_eq!((refs[1].group_index, refs[1].hook_index), (0, 0));
    // ours are excluded, missing file is empty
    install(&p, &bin()).unwrap();
    assert_eq!(find_foreign_speakers(&p).unwrap().len(), 2);
    let d = tempfile::tempdir().unwrap();
    assert!(find_foreign_speakers(&d.path().join("x.json"))
        .unwrap()
        .is_empty());
    let (_d2, p2) = setup("plain.json");
    assert!(find_foreign_speakers(&p2).unwrap().is_empty());
}

#[test]
fn find_foreign_speakers_matches_tts_executables() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("s.json");
    fs::write(
        &p,
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"/usr/bin/say hello"},{"type":"command","command":"afplay x.wav"},{"type":"command","command":"echo say"}]}]}}"#,
    )
    .unwrap();
    assert_eq!(find_foreign_speakers(&p).unwrap().len(), 2);
}

#[test]
fn remove_hooks_keeps_removed_entries_in_backup() {
    let (_d, p) = setup("owner_like.json");
    let refs = find_foreign_speakers(&p).unwrap();
    remove_hooks(&p, &refs).unwrap();
    let v = val(&p);
    assert!(v["hooks"].get("Stop").is_none());
    let ups = v["hooks"]["UserPromptSubmit"].as_array().unwrap();
    assert_eq!(ups.len(), 1);
    assert_eq!(ups[0]["hooks"].as_array().unwrap().len(), 1);
    assert_eq!(ups[0]["hooks"][0]["command"], "/opt/x/log.sh");
    let b = fs::read_to_string(bak(&p)).unwrap();
    assert_eq!(b, fixture("owner_like.json"));
    assert!(b.contains("speak.py"));
}

#[test]
fn remove_hooks_errors_when_command_changed() {
    let (_d, p) = setup("owner_like.json");
    let mut refs = find_foreign_speakers(&p).unwrap();
    refs[1].command = "something else".into();
    let before = fs::read(&p).unwrap();
    let e = remove_hooks(&p, &refs).unwrap_err();
    assert!(!e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty());
    assert_eq!(fs::read(&p).unwrap(), before);
    assert!(!bak(&p).exists());
}

#[test]
fn empty_file_is_treated_as_empty_object() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.json");
    fs::write(&p, "  \n").unwrap();
    install(&p, &bin()).unwrap();
    let v = val(&p);
    assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 1);
}

#[test]
fn install_preserves_file_mode() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, p) = setup("plain.json");
    fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
    install(&p, &bin()).unwrap();
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn install_through_symlink_writes_target() {
    let d = tempfile::tempdir().unwrap();
    let real = d.path().join("real.json");
    fs::write(&real, fixture("plain.json")).unwrap();
    let link = d.path().join("settings.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    install(&link, &bin()).unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(fs::read_to_string(&real).unwrap().contains("sezit speak"));
}

#[test]
fn restore_backup_replaces_atomically_keeping_mode_and_symlink() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let real = d.path().join("real.json");
    fs::write(&real, fixture("multi_groups.json")).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    let link = d.path().join("settings.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    install(&link, &bin()).unwrap();
    let after_install = fs::read_to_string(&real).unwrap();
    // A second name for the current inode: an in-place write would change it.
    let keep = d.path().join("keep.json");
    fs::hard_link(&real, &keep).unwrap();
    // The backup is 0644; the restored file must keep the settings file's 0600.
    fs::set_permissions(bak(&link), fs::Permissions::from_mode(0o644)).unwrap();
    uninstall(&link, true).unwrap();
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        fixture("multi_groups.json")
    );
    assert_eq!(
        fs::read_to_string(&keep).unwrap(),
        after_install,
        "written in place"
    );
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    let leftovers: Vec<_> = fs::read_dir(d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn install_repairs_hooks_of_a_copy_that_moved() {
    let (_d, p) = setup("multi_groups.json");
    let old = Path::new("/opt/homebrew/bin/sezit");
    let new = Path::new("/Users/a b/.cargo/bin/sezit");
    install(&p, old).unwrap();
    let before = val(&p);
    let r = install(&p, new).unwrap();
    assert!(r.added.is_empty());
    assert_eq!(r.already_present.len(), 2);
    assert_eq!(our_programs(&p), vec![new.to_path_buf(), new.to_path_buf()]);
    // Nothing else changed.
    install(&p, old).unwrap();
    assert_eq!(val(&p), before);
}

#[test]
fn restore_refuses_a_damaged_backup() {
    let (_d, p) = setup("multi_groups.json");
    install(&p, &bin()).unwrap();
    fs::write(bak(&p), "{\"hooks\": {\"Sto").unwrap();
    let before = fs::read(&p).unwrap();
    assert!(uninstall(&p, true).is_err());
    assert_eq!(fs::read(&p).unwrap(), before);
}

#[test]
fn settings_that_keep_claude_code_from_running_hooks_are_found() {
    use sezit::hooks::{blocked, Blocked};
    let d = tempfile::tempdir().unwrap();
    let (claude, org) = (d.path().join(".claude"), d.path().join("org"));
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::create_dir_all(org.join("managed-settings.d")).unwrap();
    let settings = claude.join("settings.json");
    assert_eq!(blocked(&settings, &org), None);
    std::fs::write(&settings, r#"{"disableAllHooks": false}"#).unwrap();
    assert_eq!(blocked(&settings, &org), None);
    std::fs::write(&settings, r#"{"disableAllHooks": true}"#).unwrap();
    assert_eq!(blocked(&settings, &org), Some(Blocked::Off));
    for f in [
        org.join("managed-settings.json"),
        org.join("managed-settings.d/50-hooks.json"),
        claude.join("remote-settings.json"),
    ] {
        std::fs::write(&f, r#"{"allowManagedHooksOnly": true}"#).unwrap();
        assert_eq!(blocked(&settings, &org), Some(Blocked::Organization));
        std::fs::remove_file(&f).unwrap();
    }
}
