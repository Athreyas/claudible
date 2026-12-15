use claudible::archive::{
    append_turns, archive_transcript, archive_transcript_at, SessionHint, SessionInfo,
};
use claudible::config::Config;
use claudible::engine::Engine;
use claudible::mute::set_muted;
use claudible::paths::Paths;
use claudible::speech::run_hook;
use claudible::transcript::{Role, Turn};
use claudible::Result;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::TempDir;

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Vec<String>>>,
}
impl Engine for Fake {
    fn speak(&self, chunks: &[String]) -> Result<()> {
        self.calls.lock().unwrap().push(chunks.to_vec());
        Ok(())
    }
    fn name(&self) -> &'static str {
        "fake"
    }
}

fn env() -> (TempDir, Paths, Config) {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let cfg = Config {
        archive_enabled: true,
        archive_dir: d.path().join("arch"),
        ..Config::default()
    };
    (d, p, cfg)
}

fn hint(id: &str, cwd: &str) -> SessionHint {
    SessionHint {
        session_id: Some(id.into()),
        cwd: Some(cwd.into()),
    }
}

fn user(t: &str) -> String {
    serde_json::json!({"type":"user","message":{"role":"user","content":t}}).to_string()
}
fn asst(t: &str) -> String {
    serde_json::json!({"type":"assistant","message":{"role":"assistant",
        "content":[{"type":"text","text":t}]}})
    .to_string()
}
fn tool(cmd: &str) -> String {
    serde_json::json!({"type":"assistant","message":{"role":"assistant",
        "content":[{"type":"tool_use","id":"x","name":"Bash","input":{"command":cmd}}]}})
    .to_string()
}
fn jsonl(lines: &[String]) -> String {
    lines.join("\n") + "\n"
}

fn md_files(root: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(md_files(&p));
            } else {
                v.push(p);
            }
        }
    }
    v
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn writes_markdown_with_frontmatter_once() {
    let (_d, p, cfg) = env();
    let h = hint("sess1", "/work/myproj");
    let t1 = jsonl(&[user("hello"), asst("hi there")]);
    archive_transcript(&p, &cfg, &h, &t1).unwrap();
    let t2 = format!("{t1}{}\n{}\n", user("more"), asst("sure"));
    archive_transcript(&p, &cfg, &h, &t2).unwrap();
    let files = md_files(&cfg.archive_dir);
    assert_eq!(files.len(), 1);
    let s = std::fs::read_to_string(&files[0]).unwrap();
    assert!(s.starts_with("---\nsession: sess1\nproject: myproj\nstarted: "));
    assert!(s.contains("\nsource: claude-code\n---\n\n"));
    assert_eq!(s.matches("---\n").count(), 2);
    assert_eq!(s.matches("session: sess1").count(), 1);
    assert!(s.contains("## User\n\nhello\n\n## Assistant\n\nhi there\n\n"));
    let name = files[0].file_name().unwrap().to_str().unwrap();
    assert!(name.ends_with("-sess1.md"));
    assert_eq!(files[0].parent().unwrap().file_name().unwrap(), "myproj");
}

#[test]
fn second_run_appends_only_new_turns() {
    let (_d, p, cfg) = env();
    let h = hint("s", "/w/proj");
    let t1 = jsonl(&[user("one"), asst("two")]);
    archive_transcript(&p, &cfg, &h, &t1).unwrap();
    archive_transcript(&p, &cfg, &h, &t1).unwrap();
    let t2 = format!("{t1}{}\n", asst("three"));
    archive_transcript(&p, &cfg, &h, &t2).unwrap();
    let s = std::fs::read_to_string(&md_files(&cfg.archive_dir)[0]).unwrap();
    assert_eq!(s.matches("one").count(), 1);
    assert_eq!(s.matches("two").count(), 1);
    assert_eq!(s.matches("three").count(), 1);
}

#[test]
fn tool_calls_are_one_line_each() {
    let (_d, p, cfg) = env();
    let t = jsonl(&[user("go"), tool("ls\n-la"), tool("pwd")]);
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), &t).unwrap();
    let s = std::fs::read_to_string(&md_files(&cfg.archive_dir)[0]).unwrap();
    let tools: Vec<&str> = s.lines().filter(|l| l.starts_with("*Tool: ")).collect();
    assert_eq!(tools.len(), 2, "{s}");
    assert!(tools.iter().all(|l| l.ends_with('*')));
    assert!(tools[0].contains("Bash"));
    assert!(s.contains("## Assistant\n\n*Tool:"));
}

#[test]
fn directory_mode_is_0700() {
    let (d, p, mut cfg) = env();
    archive_transcript(&p, &cfg, &hint("s", "/w/proj"), &jsonl(&[user("a")])).unwrap();
    assert_eq!(mode(&cfg.archive_dir.join("proj")), 0o700);
    assert_eq!(mode(&cfg.archive_dir), 0o700);
    // A pre-existing archive dir keeps its mode.
    let pre = d.path().join("pre");
    std::fs::create_dir(&pre).unwrap();
    std::fs::set_permissions(&pre, std::fs::Permissions::from_mode(0o755)).unwrap();
    cfg.archive_dir = pre.clone();
    archive_transcript(&p, &cfg, &hint("s2", "/w/proj"), &jsonl(&[user("a")])).unwrap();
    assert_eq!(mode(&pre), 0o755);
    assert_eq!(mode(&pre.join("proj")), 0o700);
}

#[test]
fn file_mode_is_0600() {
    let (_d, p, cfg) = env();
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), &jsonl(&[user("a")])).unwrap();
    assert_eq!(mode(&md_files(&cfg.archive_dir)[0]), 0o600);
}

fn hook_json(d: &TempDir, jl: &str, cwd: &str) -> String {
    let f = d.path().join("t.jsonl");
    std::fs::write(&f, jl).unwrap();
    serde_json::json!({"transcript_path": f, "session_id":"hs","cwd":cwd}).to_string()
}

#[test]
fn works_while_muted() {
    let (d, p, cfg) = env();
    set_muted(&p, true).unwrap();
    let fake = Fake::default();
    let input = hook_json(&d, &jsonl(&[user("q"), asst("answer")]), "/w/mp");
    assert_eq!(run_hook(input.as_bytes(), &p, &cfg, &fake), 0);
    assert!(fake.calls.lock().unwrap().is_empty());
    let s = std::fs::read_to_string(&md_files(&cfg.archive_dir)[0]).unwrap();
    assert!(s.contains("answer"));
}

#[test]
fn disabled_writes_nothing() {
    let (d, p, mut cfg) = env();
    cfg.archive_enabled = false;
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), &jsonl(&[user("a")])).unwrap();
    assert!(!cfg.archive_dir.exists());
    assert!(!p.state_dir.exists());
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn archive_failure_does_not_stop_speech() {
    let (d, p, cfg) = env();
    std::fs::write(&cfg.archive_dir, "i am a file").unwrap();
    let fake = Fake::default();
    let input = hook_json(&d, &jsonl(&[user("q"), asst("spoken text")]), "/w/p");
    assert_eq!(run_hook(input.as_bytes(), &p, &cfg, &fake), 0);
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn path_traversal_session_id_is_sanitized() {
    let (_d, p, cfg) = env();
    archive_transcript(
        &p,
        &cfg,
        &hint("../../etc/passwd", "/tmp/../.."),
        &jsonl(&[user("a")]),
    )
    .unwrap();
    let files = md_files(&cfg.archive_dir);
    assert_eq!(files.len(), 1);
    assert!(files[0].starts_with(&cfg.archive_dir));
    assert!(!files[0].to_string_lossy().contains(".."));
    let rel = files[0].strip_prefix(&cfg.archive_dir).unwrap();
    assert_eq!(rel.components().count(), 2);
    assert!(!cfg.archive_dir.parent().unwrap().join("etc").exists());
}

#[test]
fn no_file_created_for_empty_turns() {
    let (d, p, cfg) = env();
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), "").unwrap();
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), "not json\n").unwrap();
    assert!(!cfg.archive_dir.exists());
    assert!(!p.state_dir.exists());
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn file_name_date_is_stable_across_runs() {
    let (_d, p, cfg) = env();
    let h = hint("s", "/w/p");
    let t1 = jsonl(&[user("a")]);
    archive_transcript_at(&p, &cfg, &h, &t1, "2026-12-14T23:59:59Z").unwrap();
    let t2 = format!("{t1}{}\n", asst("b"));
    archive_transcript_at(&p, &cfg, &h, &t2, "2026-12-15T00:00:05Z").unwrap();
    let files = md_files(&cfg.archive_dir);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file_name().unwrap(), "2026-12-14-s.md");
    let s = std::fs::read_to_string(&files[0]).unwrap();
    assert!(s.contains("started: 2026-12-14T23:59:59Z"));
    assert!(s.contains("## Assistant\n\nb"));
}

#[test]
fn meta_and_system_reminder_entries_are_not_archived() {
    let (_d, p, cfg) = env();
    let meta = r#"{"type":"user","isMeta":true,"message":{"role":"user","content":[{"type":"text","text":"META SKILL BODY"}]}}"#;
    let rem = user("<system-reminder>REMINDER BODY</system-reminder>");
    let t = jsonl(&[meta.into(), rem, user("real prompt"), asst("real reply")]);
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), &t).unwrap();
    let s = std::fs::read_to_string(&md_files(&cfg.archive_dir)[0]).unwrap();
    assert!(!s.contains("META SKILL BODY"));
    assert!(!s.contains("REMINDER BODY"));
    assert!(s.contains("real prompt") && s.contains("real reply"));
}

#[test]
fn offset_not_advanced_when_append_fails() {
    let (_d, p, cfg) = env();
    let h = hint("s", "/w/p");
    let t = jsonl(&[user("keep me"), asst("and me")]);
    std::fs::write(&cfg.archive_dir, "blocker").unwrap();
    assert!(archive_transcript(&p, &cfg, &h, &t).is_err());
    assert!(!p.state_dir.join("archive").join("s.json").exists());
    std::fs::remove_file(&cfg.archive_dir).unwrap();
    archive_transcript(&p, &cfg, &h, &t).unwrap();
    let s = std::fs::read_to_string(&md_files(&cfg.archive_dir)[0]).unwrap();
    assert!(s.contains("keep me") && s.contains("and me"));
}

#[test]
fn tool_only_turn_appears() {
    let (_d, p, cfg) = env();
    let si = SessionInfo {
        id: "x".into(),
        project: "p".into(),
        started: "2026-01-02T03:04:05Z".into(),
    };
    let turns = [Turn {
        role: Role::Assistant,
        text: String::new(),
        tool_calls: vec!["Bash: ls".into()],
    }];
    append_turns(&p, &cfg, &si, &turns).unwrap();
    let s = std::fs::read_to_string(cfg.archive_dir.join("p/2026-01-02-x.md")).unwrap();
    assert!(s.ends_with("## Assistant\n\n*Tool: Bash: ls*\n\n"));
}

fn state_path(p: &Paths, id: &str) -> PathBuf {
    p.state_dir.join("archive").join(format!("{id}.json"))
}

#[test]
fn state_dir_and_file_are_private() {
    let (_d, p, cfg) = env();
    archive_transcript(&p, &cfg, &hint("s", "/w/p"), &jsonl(&[user("a")])).unwrap();
    assert_eq!(mode(&p.state_dir.join("archive")), 0o700);
    assert_eq!(mode(&state_path(&p, "s")), 0o600);
}

#[test]
fn corrupt_state_file_does_not_duplicate_transcript() {
    let (_d, p, cfg) = env();
    let h = hint("s", "/w/p");
    let t1 = jsonl(&[user("first prompt"), asst("first reply")]);
    archive_transcript(&p, &cfg, &h, &t1).unwrap();
    std::fs::write(state_path(&p, "s"), "{not json").unwrap();
    let t2 = format!("{t1}{}\n", asst("later reply"));
    archive_transcript(&p, &cfg, &h, &t2).unwrap();
    let files = md_files(&cfg.archive_dir);
    assert_eq!(files.len(), 1);
    let s = std::fs::read_to_string(&files[0]).unwrap();
    assert_eq!(s.matches("first prompt").count(), 1);
    assert_eq!(s.matches("first reply").count(), 1);
    assert!(state_path(&p, "s.json")
        .with_file_name("s.json.corrupt")
        .exists());
    // Archiving continues normally afterwards.
    let t3 = format!("{t2}{}\n", asst("newest reply"));
    archive_transcript(&p, &cfg, &h, &t3).unwrap();
    let s = std::fs::read_to_string(&files[0]).unwrap();
    assert_eq!(s.matches("newest reply").count(), 1);
    assert_eq!(s.matches("first prompt").count(), 1);
}

#[test]
fn truncated_transcript_restarts_archive_from_start() {
    let (_d, p, cfg) = env();
    let h = hint("s", "/w/p");
    let t1 = jsonl(&[user("old one"), asst("old two"), asst("old three")]);
    archive_transcript(&p, &cfg, &h, &t1).unwrap();
    let t2 = jsonl(&[user("fresh prompt")]);
    archive_transcript(&p, &cfg, &h, &t2).unwrap();
    let s = std::fs::read_to_string(&md_files(&cfg.archive_dir)[0]).unwrap();
    assert_eq!(s.matches("*Transcript restarted*").count(), 1);
    assert!(s.contains("*Transcript restarted*\n\n## User\n\nfresh prompt"));
    assert_eq!(s.matches("old one").count(), 1);
}

#[test]
fn cwd_change_mid_session_keeps_same_file() {
    let (_d, p, cfg) = env();
    let t1 = jsonl(&[user("a")]);
    archive_transcript(&p, &cfg, &hint("s", "/w/one"), &t1).unwrap();
    let t2 = format!("{t1}{}\n", asst("b"));
    archive_transcript(&p, &cfg, &hint("s", "/w/two"), &t2).unwrap();
    let files = md_files(&cfg.archive_dir);
    assert_eq!(files.len(), 1);
    assert!(files[0].starts_with(cfg.archive_dir.join("one")));
    assert!(!cfg.archive_dir.join("two").exists());
    let s = std::fs::read_to_string(&files[0]).unwrap();
    assert_eq!(s.matches("source: claude-code").count(), 1);
    assert!(s.contains("## Assistant\n\nb"));
}

#[test]
fn state_file_pointing_outside_archive_is_rejected() {
    let (d, p, cfg) = env();
    let h = hint("s", "/w/p");
    let t1 = jsonl(&[user("a")]);
    archive_transcript(&p, &cfg, &h, &t1).unwrap();
    let victim = d.path().join("victim.md");
    std::fs::write(&victim, "untouched").unwrap();
    let evil = serde_json::json!({"offset":0,"file":victim,"started":"2026-01-01T00:00:00Z"});
    std::fs::write(state_path(&p, "s"), evil.to_string()).unwrap();
    let t2 = format!("{t1}{}\n", asst("b"));
    archive_transcript(&p, &cfg, &h, &t2).unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
    assert!(state_path(&p, "s")
        .with_file_name("s.json.corrupt")
        .exists());
}
