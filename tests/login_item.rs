mod common;
use claudible::login_item::*;
use common::FakeCtl;
use std::path::Path;

#[test]
fn login_item_writes_plist_with_absolute_path_and_runatload() {
    let d = tempfile::tempdir().unwrap();
    let ctl = FakeCtl::default();
    let bin = Path::new("/opt/homebrew/bin/claudible");
    enable(d.path(), bin, &ctl).unwrap();
    let plist = d.path().join("com.claudible.menubar.plist");
    let text = std::fs::read_to_string(&plist).unwrap();
    assert!(text.contains("<string>com.claudible.menubar</string>"));
    assert!(text.contains("<string>/opt/homebrew/bin/claudible</string>"));
    assert!(text.contains("<string>menubar</string>"));
    assert!(text.contains("<key>RunAtLoad</key>\n\t<true/>"));
    assert!(text.contains("<key>KeepAlive</key>\n\t<false/>"));
    assert!(text.contains("<string>Interactive</string>"));
    assert!(is_enabled(d.path()));
    assert!(ctl
        .calls
        .borrow()
        .iter()
        .any(|c| c == &format!("bootstrap {}", plist.display())));
}

#[test]
fn login_item_disable_removes_plist() {
    let d = tempfile::tempdir().unwrap();
    let ctl = FakeCtl::default();
    enable(d.path(), Path::new("/x/claudible"), &ctl).unwrap();
    disable(d.path(), &ctl).unwrap();
    assert!(!is_enabled(d.path()));
    assert!(ctl
        .calls
        .borrow()
        .iter()
        .any(|c| c == "bootout com.claudible.menubar"));
    // disabling again is fine
    disable(d.path(), &ctl).unwrap();
}

#[test]
fn login_item_enable_is_idempotent() {
    let d = tempfile::tempdir().unwrap();
    let ctl = FakeCtl::default();
    let bin = Path::new("/x/claudible");
    enable(d.path(), bin, &ctl).unwrap();
    let first = std::fs::read_to_string(d.path().join("com.claudible.menubar.plist")).unwrap();
    enable(d.path(), bin, &ctl).unwrap();
    let second = std::fs::read_to_string(d.path().join("com.claudible.menubar.plist")).unwrap();
    assert_eq!(first, second);
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
}

/// Stopping launchd's job can end the process that asks for it, so the file has
/// to be gone by then.
#[test]
fn login_item_disable_removes_the_file_before_stopping_the_app() {
    struct Check<'a>(&'a Path);
    impl LaunchCtl for Check<'_> {
        fn bootstrap(&self, _: &Path) -> claudible::Result<()> {
            Ok(())
        }
        fn bootout(&self, _: &str) -> claudible::Result<()> {
            assert!(!is_enabled(self.0));
            Ok(())
        }
    }
    let d = tempfile::tempdir().unwrap();
    add(d.path(), Path::new("/x/claudible")).unwrap();
    disable(d.path(), &Check(d.path())).unwrap();
}
