use claudible::clean::{chunk, clean};
use std::fs;

#[test]
fn fixture_replies_leak_no_paths_backticks_or_tables() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/replies");
    let mut count = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        count += 1;
        let raw = fs::read_to_string(&path).unwrap();
        for notice in [true, false] {
            let out = clean(&raw, notice);
            let name = path.display();
            assert!(!out.contains('/'), "{name}: path char in {out:?}");
            assert!(!out.contains("~/"), "{name}: {out:?}");
            assert!(!out.contains("src/"), "{name}: {out:?}");
            assert!(!out.contains('`'), "{name}: backtick in {out:?}");
            assert!(!out.contains('|'), "{name}: table char in {out:?}");
            assert!(!out.contains("cargo build"), "{name}: command leaked");
            for c in chunk(&out, 250) {
                assert!(!c.is_empty());
            }
        }
    }
    assert!(count >= 5, "need at least 5 fixtures, found {count}");
}

/// The example in the README's picture (docs/images/screen-to-voice.svg).
#[test]
fn the_readme_example_is_what_is_spoken() {
    let reply = "Fixed the login bug. The session expired a second too early, \
        so people were signed out as they typed.\n\n\
        ```rust\nlet ttl = Duration::from_secs(3600);\n```\n\n\
        $ cargo test\n\n\
        All 42 tests pass. Details are in the [pull request](https://example.com/pr/7).";
    assert_eq!(
        clean(reply, true),
        "Fixed the login bug. The session expired a second too early, \
        so people were signed out as they typed. Code block skipped. \
        All 42 tests pass. Details are in the pull request."
    );
}
