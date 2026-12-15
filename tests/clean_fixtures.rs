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
