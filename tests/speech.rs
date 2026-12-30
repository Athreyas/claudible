use sezit::config::{Config, ReadMode};
use sezit::engine::Engine;
use sezit::mute::{is_muted, set_muted};
use sezit::paths::Paths;
use sezit::speech::{process_start_time, run_hook, stop, PidRecord};
use sezit::Result;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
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

struct Sleeper(Child);
impl Sleeper {
    fn spawn(sh: &str) -> Sleeper {
        let mut c = Command::new("sh");
        c.args(["-c", sh]);
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        Sleeper(c.spawn().unwrap())
    }
    fn pid(&self) -> u32 {
        self.0.id()
    }
    fn alive(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
    fn wait_dead(&mut self) -> bool {
        for _ in 0..100 {
            if !self.alive() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }
}
impl Drop for Sleeper {
    fn drop(&mut self) {
        unsafe { libc::kill(-(self.0.id() as i32), libc::SIGKILL) };
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn setup() -> (TempDir, Paths) {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    (d, p)
}

fn transcript(d: &TempDir, text: &str) -> String {
    let line = serde_json::json!({"type":"assistant","message":{"role":"assistant",
        "content":[{"type":"text","text":text}]}});
    let f = d.path().join("t.jsonl");
    std::fs::write(&f, format!("{line}\n")).unwrap();
    serde_json::json!({"transcript_path": f, "session_id":"s","cwd":"/tmp"}).to_string()
}

fn record_for(s: &Sleeper, p: &Paths, started_delta: u64) -> PidRecord {
    let started = process_start_time(s.pid()).unwrap() + started_delta;
    let rec = PidRecord {
        pid: s.pid(),
        started,
    };
    std::fs::create_dir_all(&p.state_dir).unwrap();
    std::fs::write(
        p.state_dir.join("speaking.pid"),
        serde_json::to_string(&rec).unwrap(),
    )
    .unwrap();
    rec
}

#[test]
fn hook_speaks_final_answer_chunks() {
    let (d, p) = setup();
    let f = Fake::default();
    let input = transcript(&d, "Hello there. All done.");
    assert_eq!(run_hook(input.as_bytes(), &p, &Config::default(), &f), 0);
    let calls = f.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].join(" ").contains("Hello there."));
    assert!(!p.state_dir.join("speaking.pid").exists());
}

#[test]
fn hook_exits_zero_on_garbage_stdin() {
    let (_d, p) = setup();
    let f = Fake::default();
    for input in [
        "",
        "not json",
        "{\"transcript_path\":\"/nonexistent\"}",
        "{}",
    ] {
        assert_eq!(run_hook(input.as_bytes(), &p, &Config::default(), &f), 0);
    }
    assert!(f.calls.lock().unwrap().is_empty());
    assert!(p.log_file.exists());
}

#[test]
fn muted_hook_speaks_nothing() {
    let (d, p) = setup();
    set_muted(&p, true).unwrap();
    assert!(is_muted(&p));
    let f = Fake::default();
    let input = transcript(&d, "Hello there.");
    assert_eq!(run_hook(input.as_bytes(), &p, &Config::default(), &f), 0);
    assert!(f.calls.lock().unwrap().is_empty());
}

#[test]
fn hook_writes_last_reply() {
    let (d, p) = setup();
    let f = Fake::default();
    let input = transcript(&d, "Hello there.");
    run_hook(input.as_bytes(), &p, &Config::default(), &f);
    assert_eq!(
        std::fs::read_to_string(&p.last_reply).unwrap().trim(),
        "Hello there."
    );
    // also when muted
    set_muted(&p, true).unwrap();
    let input = transcript(&d, "Muted words.");
    run_hook(input.as_bytes(), &p, &Config::default(), &f);
    assert_eq!(
        std::fs::read_to_string(&p.last_reply).unwrap().trim(),
        "Muted words."
    );
}

#[test]
fn new_reply_interrupts_previous() {
    let (d, p) = setup();
    let mut s = Sleeper::spawn("sleep 30");
    record_for(&s, &p, 0);
    let f = Fake::default();
    let input = transcript(&d, "Next reply.");
    run_hook(input.as_bytes(), &p, &Config::default(), &f);
    assert!(s.wait_dead());
    assert_eq!(f.calls.lock().unwrap().len(), 1);
}

#[test]
fn stop_kills_child_of_speaker_group() {
    let (_d, p) = setup();
    let mut s = Sleeper::spawn("sleep 30 & wait");
    std::thread::sleep(std::time::Duration::from_millis(300));
    record_for(&s, &p, 0);
    let out = Command::new("pgrep")
        .args(["-g", &s.pid().to_string(), "-x", "sleep"])
        .output()
        .unwrap();
    let child: i32 = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .expect("group has a sleep child")
        .parse()
        .unwrap();
    stop(&p).unwrap();
    assert!(s.wait_dead());
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_ne!(unsafe { libc::kill(child, 0) }, 0, "child still alive");
}

#[test]
fn stop_ignores_pid_with_wrong_start_time() {
    let (_d, p) = setup();
    let mut s = Sleeper::spawn("sleep 30");
    record_for(&s, &p, 1000);
    stop(&p).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(s.alive());
    assert!(!p.state_dir.join("speaking.pid").exists());
}

#[test]
fn stop_with_no_pid_file_is_ok() {
    let (_d, p) = setup();
    stop(&p).unwrap();
}

#[test]
fn unwritable_state_dir_logs_and_exits_zero() {
    use std::os::unix::fs::PermissionsExt;
    let (d, p) = setup();
    std::fs::create_dir_all(&p.state_dir).unwrap();
    std::fs::set_permissions(&p.state_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let f = Fake::default();
    let input = transcript(&d, "Hello there.");
    let rc = run_hook(input.as_bytes(), &p, &Config::default(), &f);
    std::fs::set_permissions(&p.state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(rc, 0);
}

#[test]
fn summary_mode_speaks_first_n_sentences() {
    let (d, p) = setup();
    let f = Fake::default();
    let cfg = Config {
        read_mode: ReadMode::Summary,
        summary_sentences: 2,
        ..Config::default()
    };
    let input = transcript(&d, "One is here. Two is here. Three is here.");
    run_hook(input.as_bytes(), &p, &cfg, &f);
    let spoken = f.calls.lock().unwrap()[0].join(" ");
    assert!(spoken.contains("Two is here."));
    assert!(!spoken.contains("Three"));
}

fn forged_record(p: &Paths, pid: u32) {
    std::fs::create_dir_all(&p.state_dir).unwrap();
    std::fs::write(
        p.state_dir.join("speaking.pid"),
        format!("{{\"pid\":{pid},\"started\":0}}"),
    )
    .unwrap();
}

#[test]
fn stop_refuses_invalid_pids_and_removes_record() {
    for pid in [0u32, 1, i32::MAX as u32 + 1, u32::MAX] {
        let (_d, p) = setup();
        // canary in the test's own process group must survive
        let mut canary = Command::new("sleep").arg("30").spawn().unwrap();
        forged_record(&p, pid);
        stop(&p).unwrap();
        assert!(!p.state_dir.join("speaking.pid").exists(), "pid {pid}");
        assert!(canary.try_wait().unwrap().is_none(), "pid {pid}");
        let _ = canary.kill();
        let _ = canary.wait();
    }
}

#[test]
fn speak_subcommand_detaches_stdio() {
    use std::io::{Read, Write};
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let d = tempfile::tempdir().unwrap();
    let bin = d.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("say");
    std::fs::write(&fake, "#!/bin/sh\nsleep 5\n").unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let input = transcript(&d, "Hello there.");
    let exe = env!("CARGO_BIN_EXE_sezit");
    let tools = bin;
    let mk = |arg: &str| {
        let mut c = Command::new(exe);
        c.arg(arg)
            .env("SEZIT_HOME", d.path())
            .env("CLAUDE_HOME", d.path().join(".claude"))
            .env("SEZIT_TEST_TOOLS", &tools);
        c
    };
    let start = Instant::now();
    let mut child = mk("speak")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let status = child.wait().unwrap();
    let mut buf = Vec::new();
    // EOF only arrives once no detached process holds the pipes.
    out.read_to_end(&mut buf).unwrap();
    err.read_to_end(&mut buf).unwrap();
    let elapsed = start.elapsed();
    let _ = mk("stop").status();
    assert!(status.success());
    assert!(buf.is_empty());
    assert!(
        elapsed < Duration::from_secs(3),
        "pipes held for {elapsed:?}"
    );
}

fn fake_say_env(d: &TempDir) -> std::path::PathBuf {
    let bin = d.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("say");
    std::fs::write(&fake, "#!/bin/sh\nsleep 5\n").unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    bin
}

fn wait_for(f: impl Fn() -> bool) -> bool {
    for _ in 0..100 {
        if f() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

#[test]
fn say_test_writes_pid_record_and_is_stoppable() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let tools = fake_say_env(&d);
    let exe = env!("CARGO_BIN_EXE_sezit");
    let mk = |arg: &str| {
        let mut c = Command::new(exe);
        c.arg(arg)
            .env("SEZIT_HOME", d.path())
            .env("CLAUDE_HOME", d.path().join(".claude"))
            .env("SEZIT_TEST_TOOLS", &tools)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        c
    };
    let start = std::time::Instant::now();
    assert!(mk("say-test").status().unwrap().success());
    assert!(
        start.elapsed() < std::time::Duration::from_secs(3),
        "say-test did not detach"
    );
    let pid_file = p.state_dir.join("speaking.pid");
    assert!(wait_for(|| pid_file.exists()), "no speaker pid record");
    let rec: PidRecord =
        serde_json::from_str(&std::fs::read_to_string(&pid_file).unwrap()).unwrap();
    assert!(process_start_time(rec.pid).is_some(), "speaker not running");
    assert!(mk("stop").status().unwrap().success());
    assert!(
        wait_for(|| process_start_time(rec.pid).is_none() && !pid_file.exists()),
        "stop did not interrupt say-test"
    );
}

/// Engine that records the pid-file mode seen while it is "speaking".
struct ModeProbe {
    pid_file: std::path::PathBuf,
    seen: Mutex<Option<u32>>,
}
impl Engine for ModeProbe {
    fn speak(&self, _chunks: &[String]) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let m = std::fs::metadata(&self.pid_file).map(|m| m.permissions().mode() & 0o777);
        *self.seen.lock().unwrap() = m.ok();
        Ok(())
    }
    fn name(&self) -> &'static str {
        "probe"
    }
}

#[test]
fn state_dir_is_0700_and_files_0600() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let (d, p) = setup();
    let probe = ModeProbe {
        pid_file: p.state_dir.join("speaking.pid"),
        seen: Mutex::new(None),
    };
    let input = transcript(&d, "Private words.");
    run_hook(input.as_bytes(), &p, &Config::default(), &probe);
    sezit::log::log(&p, "probe line");
    assert_eq!(mode(&p.state_dir), 0o700);
    assert_eq!(mode(&p.last_reply), 0o600);
    assert_eq!(mode(&p.log_file), 0o600);
    assert_eq!(*probe.seen.lock().unwrap(), Some(0o600), "pid file mode");
}

#[test]
fn unremovable_old_pid_file_does_not_abort_speech() {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::geteuid() } == 0 {
        return; // root ignores directory permissions
    }
    let (_d, p) = setup();
    std::fs::create_dir_all(&p.state_dir).unwrap();
    // A record for a process that is not running, and a log we can still append to.
    let stale = PidRecord {
        pid: 999_999,
        started: 1,
    };
    std::fs::write(
        p.state_dir.join("speaking.pid"),
        serde_json::to_string(&stale).unwrap(),
    )
    .unwrap();
    std::fs::write(&p.log_file, "").unwrap();
    std::fs::set_permissions(&p.state_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let f = Fake::default();
    let r = sezit::speech::speak_text(&p, &f, "Still spoken.");
    std::fs::set_permissions(&p.state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    r.unwrap();
    assert_eq!(f.calls.lock().unwrap().len(), 1, "speech was aborted");
    let log = std::fs::read_to_string(&p.log_file).unwrap();
    assert!(log.contains("speaker record"), "{log}");
}

fn hook_for_path(path: &std::path::Path) -> String {
    serde_json::json!({"transcript_path": path, "session_id":"s","cwd":"/tmp"}).to_string()
}

#[test]
fn fifo_transcript_path_does_not_hang() {
    let (d, p) = setup();
    let fifo = d.path().join("pipe.jsonl");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let input = hook_for_path(&fifo);
    let (tx, rx) = std::sync::mpsc::channel();
    let p2 = p.clone();
    std::thread::spawn(move || {
        let f = Fake::default();
        run_hook(input.as_bytes(), &p2, &Config::default(), &f);
        let _ = tx.send(f.calls.lock().unwrap().len());
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(3));
    if got.is_err() {
        // Unblock the stuck reader so the thread can finish, then fail.
        let _ = std::fs::OpenOptions::new().write(true).open(&fifo);
    }
    assert_eq!(got.expect("run_hook hung on a FIFO"), 0);
    let log = std::fs::read_to_string(&p.log_file).unwrap();
    assert!(log.contains("not a regular file"), "{log}");
}

#[test]
fn oversized_transcript_is_skipped() {
    let (d, p) = setup();
    let big = d.path().join("big.jsonl");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(300 * 1024 * 1024).unwrap(); // sparse
    drop(f);
    let fake = Fake::default();
    run_hook(
        hook_for_path(&big).as_bytes(),
        &p,
        &Config::default(),
        &fake,
    );
    assert!(fake.calls.lock().unwrap().is_empty());
    let log = std::fs::read_to_string(&p.log_file).unwrap();
    assert!(log.contains("too large"), "{log}");
}

fn spoken(f: &Fake) -> String {
    f.calls.lock().unwrap().last().unwrap().join(" ")
}

/// Claude Code writes the transcript in the background, so at the Stop hook it
/// can still end with the previous turn.
#[test]
fn reads_the_reply_sent_with_the_hook() {
    let (d, p) = setup();
    let f = Fake::default();
    let file = d.path().join("t.jsonl");
    let user = |t: &str| serde_json::json!({"type":"user","message":{"role":"user","content":t}});
    let reply = |t: &str| {
        serde_json::json!({"type":"assistant","message":{"role":"assistant",
            "content":[{"type":"text","text":t}]}})
    };
    let hook = |last: Option<&str>| {
        serde_json::json!({"transcript_path": file, "last_assistant_message": last}).to_string()
    };
    let lines = format!(
        "{}\n{}\n{}\n",
        user("one"),
        reply("Old answer."),
        user("two")
    );
    std::fs::write(&file, &lines).unwrap();
    let mut cfg = Config::default();
    for mode in [
        ReadMode::FinalAnswer,
        ReadMode::Summary,
        ReadMode::Everything,
    ] {
        cfg.read_mode = mode;
        run_hook(hook(Some("New answer.")).as_bytes(), &p, &cfg, &f);
        assert_eq!(spoken(&f), "New answer.", "{mode:?}");
    }
    // An older Claude Code sends no text: silence beats the previous answer.
    let n = f.calls.lock().unwrap().len();
    run_hook(hook(None).as_bytes(), &p, &Config::default(), &f);
    assert_eq!(f.calls.lock().unwrap().len(), n);
    // Everything: what came before is kept, and nothing is read twice.
    std::fs::write(&file, format!("{lines}{}\n", reply("Looking."))).unwrap();
    run_hook(hook(Some("New answer.")).as_bytes(), &p, &cfg, &f);
    assert_eq!(spoken(&f), "Looking. New answer.");
    std::fs::write(
        &file,
        format!("{lines}{}\n{}\n", reply("Looking."), reply("New answer.")),
    )
    .unwrap();
    run_hook(hook(Some("New answer.")).as_bytes(), &p, &cfg, &f);
    assert_eq!(spoken(&f), "Looking. New answer.");
    // The transcript is missing altogether.
    std::fs::remove_file(&file).unwrap();
    run_hook(hook(Some("Still here.")).as_bytes(), &p, &cfg, &f);
    assert_eq!(spoken(&f), "Still here.");
}

#[test]
fn summary_skips_code_and_reads_on() {
    let (d, p) = setup();
    let f = Fake::default();
    let cfg = Config {
        read_mode: ReadMode::Summary,
        summary_sentences: 2,
        ..Config::default()
    };
    let input = transcript(
        &d,
        "Fixed it.\n```sh\nrm -rf x. y. z.\n```\nTests pass. Bye.",
    );
    run_hook(input.as_bytes(), &p, &cfg, &f);
    assert_eq!(spoken(&f), "Fixed it. Code block skipped. Tests pass.");
}

#[test]
fn stop_removes_audio_left_by_the_speaker() {
    let (_d, p) = setup();
    let mut s = Sleeper::spawn("sleep 30");
    record_for(&s, &p, 0);
    let wav = p.state_dir.join("kokoro-12-0.wav");
    std::fs::write(&wav, b"x").unwrap();
    stop(&p).unwrap();
    assert!(s.wait_dead());
    assert!(!wav.exists());
}

/// Replies finishing together in several sessions: one is read, and stopping
/// leaves no reader behind.
#[test]
fn readings_started_together_leave_one() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let tools = fake_say_env(&d);
    let pids = d.path().join("pids");
    std::fs::write(
        d.path().join("bin").join("say"),
        format!(
            "#!/bin/sh\necho $$ >> '{}'\nexec sleep 20\n",
            pids.display()
        ),
    )
    .unwrap();
    std::fs::create_dir_all(&p.state_dir).unwrap();
    std::fs::write(&p.last_reply, "A reply.").unwrap();
    let mk = |arg: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_sezit"));
        c.arg(arg)
            .env("SEZIT_HOME", d.path())
            .env("CLAUDE_HOME", d.path().join(".claude"))
            .env("SEZIT_TEST_TOOLS", &tools);
        c
    };
    let alive = || {
        std::fs::read_to_string(&pids)
            .unwrap_or_default()
            .lines()
            .filter(|l| process_start_time(l.parse().unwrap()).is_some())
            .count()
    };
    let mut all: Vec<_> = (0..12).map(|_| mk("repeat").spawn().unwrap()).collect();
    for c in &mut all {
        c.wait().unwrap();
    }
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(alive(), 1, "readings at the same time");
    assert!(mk("stop").status().unwrap().success());
    assert!(wait_for(|| alive() == 0), "a reading outlived stop");
}

/// The reply must not be in any program's arguments, where other accounts on
/// the Mac could read it.
#[test]
fn the_reply_reaches_say_through_a_pipe() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    let tools = fake_say_env(&d);
    let seen = d.path().join("seen");
    std::fs::write(
        tools.join("say"),
        format!(
            "#!/bin/sh\necho \"args $*\" >> '{0}'\ncat >> '{0}'\n",
            seen.display()
        ),
    )
    .unwrap();
    std::fs::create_dir_all(&p.state_dir).unwrap();
    std::fs::write(&p.last_reply, "Private words, [[volm 0]] all of them.").unwrap();
    let ok = Command::new(env!("CARGO_BIN_EXE_sezit"))
        .arg("repeat")
        .env("SEZIT_HOME", d.path())
        .env("CLAUDE_HOME", d.path().join(".claude"))
        .env("SEZIT_TEST_TOOLS", &tools)
        .status()
        .unwrap();
    assert!(ok.success());
    let text = || std::fs::read_to_string(&seen).unwrap_or_default();
    assert!(wait_for(|| text().contains("all of them.")), "{}", text());
    let args: String = text().lines().filter(|l| l.starts_with("args")).collect();
    assert!(!args.contains("Private"), "{args}");
    assert!(!text().contains("[["), "{}", text());
}

#[test]
fn what_became_of_the_last_reply_is_kept() {
    use sezit::heard::{forget, last, Outcome};
    let (d, p) = setup();
    let t = d.path().join("t.jsonl");
    std::fs::write(
        &t,
        r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Done."}]}}"#,
    )
    .unwrap();
    let hook = hook_for_path(&t);
    let run = |hook: &str| {
        run_hook(hook.as_bytes(), &p, &Config::default(), &Fake::default());
        last(&p).unwrap().outcome
    };
    assert_eq!(last(&p), None);
    assert_eq!(run(&hook), Outcome::Read);
    sezit::mute::set_muted(&p, true).unwrap();
    assert_eq!(run(&hook), Outcome::Muted);
    sezit::mute::set_muted(&p, false).unwrap();
    std::fs::write(&t, "").unwrap();
    assert_eq!(run(&hook), Outcome::Nothing);
    assert!(matches!(run("not json"), Outcome::Failed(_)));
    forget(&p);
    assert_eq!(last(&p), None);
}
