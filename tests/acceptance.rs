//! Spec section 8 acceptance: `setup` then `uninstall` leaves settings.json
//! semantically identical (same keys, same order, same other hooks).
//! Everything runs in scratch directories through the library API.
mod common;
use claudible::paths::Paths;
use claudible::setup::run_setup;
use claudible::uninstall::run_uninstall;
use common::{FakeCtl, Script};
use std::fs;
use std::path::Path;

const BIN: &str = "/opt/homebrew/bin/claudible";

/// Parsed JSON re-serialised compactly: equal strings mean equal keys, values
/// and key order.
fn canonical(path: &Path) -> String {
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    serde_json::to_string(&v).unwrap()
}

fn round_trip(fixture: &str, remove_foreign: bool) {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    fs::create_dir_all(&p.claude_dir).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/settings")
        .join(fixture);
    fs::copy(&src, &p.claude_settings).unwrap();
    let before = canonical(&p.claude_settings);

    let script = Script::new(0, vec![("other speaker", remove_foreign)]);
    let ctl = FakeCtl::default();
    run_setup(&script, &p, Path::new(BIN), &ctl).unwrap();
    let during = fs::read_to_string(&p.claude_settings).unwrap();
    assert!(
        during.contains(&format!("{BIN} speak")) && during.contains(&format!("{BIN} stop")),
        "{fixture}: setup did not install hooks"
    );

    run_uninstall(&p, false, false, &ctl).unwrap();
    if !remove_foreign {
        assert_eq!(
            canonical(&p.claude_settings),
            before,
            "{fixture}: settings.json changed after setup + uninstall"
        );
    } else {
        // Removing the old speaker was consented to, so the file may differ,
        // but our own entries must be gone.
        let after = fs::read_to_string(&p.claude_settings).unwrap();
        assert!(!after.contains(BIN), "{fixture}: our hooks left behind");
    }
}

#[test]
fn setup_then_uninstall_restores_settings_semantically() {
    // Declining to remove other speakers keeps every pre-existing hook.
    for f in [
        "plain.json",
        "no_hooks.json",
        "multi_groups.json",
        "owner_like.json",
    ] {
        round_trip(f, false);
    }
}

#[test]
fn setup_then_uninstall_leaves_no_hooks_when_old_speaker_removed() {
    round_trip("owner_like.json", true);
}

#[test]
fn setup_creates_the_settings_file_when_missing_and_uninstall_keeps_it_valid() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let ctl = FakeCtl::default();
    run_setup(&Script::new(0, vec![]), &p, Path::new(BIN), &ctl).unwrap();
    assert!(p.claude_settings.exists());
    run_uninstall(&p, false, false, &ctl).unwrap();
    let text = fs::read_to_string(&p.claude_settings).unwrap_or_default();
    assert!(!text.contains(BIN));
    if !text.trim().is_empty() {
        serde_json::from_str::<serde_json::Value>(&text).unwrap();
    }
}
