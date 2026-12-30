use crate::clean::{chunk, clean, summary};
use crate::config::{Config, EngineKind, ReadMode};
use crate::engine::Engine;
use crate::fsutil::{create_private_dir, write_atomic};
use crate::heard::{self, Outcome};
use crate::log::log;
use crate::mute::is_muted;
use crate::paths::Paths;
use crate::transcript;
use crate::{Result, SezitError};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::PathBuf;
use sysinfo::{Pid, ProcessesToUpdate, System};

const CHUNK_CHARS: usize = 250;

/// Longest transcript the hook will read; larger files are skipped.
const MAX_TRANSCRIPT_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PidRecord {
    pub pid: u32,
    pub started: u64,
}

#[derive(Deserialize)]
struct HookInput {
    transcript_path: PathBuf,
    session_id: Option<String>,
    cwd: Option<PathBuf>,
    /// The turn's final text. The transcript is written asynchronously and may
    /// not have it yet, so this wins when Claude Code sends it.
    last_assistant_message: Option<String>,
}

fn pid_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("speaking.pid")
}

/// Process start time (seconds since epoch) as reported by sysinfo, if alive.
pub fn process_start_time(pid: u32) -> Option<u64> {
    let mut sys = System::new().ok()?;
    let p = Pid::from_u32(pid);
    sys.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
    sys.process(p).map(|proc_| proc_.start_time())
}

fn read_record(paths: &Paths) -> Option<PidRecord> {
    let text = std::fs::read_to_string(pid_file(paths)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Whether a reply is being read aloud right now.
pub fn is_speaking(paths: &Paths) -> bool {
    read_record(paths).is_some_and(|r| process_start_time(r.pid) == Some(r.started))
}

/// Stop the reading in progress, if any. Only signals a process whose pid and
/// start time both match the recorded speaker.
pub fn stop(paths: &Paths) -> Result<()> {
    let file = pid_file(paths);
    let Some(rec) = read_record(paths) else {
        // Absent or unparsable: nothing trustworthy to signal.
        let _ = std::fs::remove_file(&file);
        return Ok(());
    };
    if rec.pid <= 1 || rec.pid > i32::MAX as u32 {
        log(paths, &format!("ignoring invalid speaker pid {}", rec.pid));
    } else if process_start_time(rec.pid) == Some(rec.started) {
        let pid = rec.pid as libc::pid_t;
        // SAFETY: plain signal syscalls on a verified, range-checked pid.
        let rc = unsafe { libc::kill(-pid, libc::SIGTERM) };
        if rc == 0 {
            // A program the speaker was just starting can miss the signal and
            // would read on, with nobody left to stop it. Ask until all are gone.
            let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
            while std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(10));
                // SAFETY: as above; the group outlives its leader only while a
                // member is left, so the number can't be someone else's.
                if unsafe { libc::kill(-pid, libc::SIGTERM) } != 0 {
                    break;
                }
            }
        }
        // The speaker can't tidy up after a signal; its audio is the reply.
        remove_audio(paths);
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
                    log(
                        paths,
                        &format!("kill({pid}) failed: {}", std::io::Error::last_os_error()),
                    );
                }
            } else {
                log(paths, &format!("kill(-{pid}) failed: {err}"));
            }
        }
    }
    match std::fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SezitError::new(
            "Can't clear the speaker record",
            format!("{}: {e}", file.display()),
            "Check that the state directory is writable",
        )),
    }
}

/// Delete Kokoro's temporary audio files.
pub fn remove_audio(paths: &Paths) {
    let Ok(dir) = std::fs::read_dir(&paths.state_dir) else {
        return;
    };
    for e in dir.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("kokoro-") && name.ends_with(".wav") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Held while one speaker takes over from another, so that replies finishing
/// together in two sessions can't both start. Best effort.
struct TurnLock(#[allow(dead_code)] Option<std::fs::File>);

impl TurnLock {
    fn take(paths: &Paths) -> TurnLock {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsRawFd;
        let _ = create_private_dir(&paths.state_dir);
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(paths.state_dir.join("speaking.lock"))
            .ok();
        if let Some(f) = &f {
            // SAFETY: flock on an fd we own; released when it is closed.
            unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
        }
        TurnLock(f)
    }
}

fn reply_text(cfg: &Config, jsonl: &str, last: Option<String>) -> Option<String> {
    let raw = match cfg.read_mode {
        ReadMode::Everything => match (transcript::since_last_prompt(jsonl), last) {
            (Some(text), Some(last)) if !text.contains(last.trim()) => format!("{text}\n{last}"),
            (text, last) => text.or(last)?,
        },
        ReadMode::FinalAnswer | ReadMode::Summary => {
            last.or_else(|| transcript::final_answer(jsonl))?
        }
    };
    let text = clean(&raw, cfg.code_notice);
    Some(match cfg.read_mode {
        ReadMode::Summary => summary(&text, cfg.summary_sentences),
        ReadMode::FinalAnswer | ReadMode::Everything => text,
    })
}

/// Read the transcript, but only a regular file of sane size: a FIFO or
/// /dev/zero must neither hang the hook nor exhaust memory.
fn read_transcript(path: &std::path::Path) -> Result<String> {
    let fail =
        |why: String| SezitError::new("Can't read the transcript", why, "Nothing was spoken");
    let meta = std::fs::metadata(path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(fail(format!("{} is not a regular file", path.display())));
    }
    if meta.len() > MAX_TRANSCRIPT_BYTES {
        return Err(fail(format!(
            "{} is too large ({} bytes; the limit is {MAX_TRANSCRIPT_BYTES})",
            path.display(),
            meta.len()
        )));
    }
    let file = std::fs::File::open(path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
    let mut text = String::new();
    file.take(MAX_TRANSCRIPT_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| fail(format!("{}: {e}", path.display())))?;
    Ok(text)
}

/// The transcript once it holds the reply, or as it is after a second, so that
/// the saved copy of a session does not miss its last reply.
fn settled(path: &std::path::Path, jsonl: &str, last: Option<&str>) -> String {
    let mut text = jsonl.to_string();
    let Some(last) = last.map(str::trim) else {
        return text;
    };
    for _ in 0..10 {
        if transcript::final_answer(&text).is_some_and(|t| t.contains(last)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Ok(t) = read_transcript(path) {
            text = t;
        }
    }
    text
}

/// Hook entry point. Always returns 0 and never prints.
pub fn run_hook(mut stdin: impl Read, paths: &Paths, cfg: &Config, engine: &dyn Engine) -> i32 {
    if let Err(e) = hook_inner(&mut stdin, paths, cfg, engine) {
        log(paths, &format!("speak failed: {e}"));
        heard::record(paths, Outcome::Failed(format!("{}: {}", e.what, e.why)));
    }
    0
}

fn hook_inner(
    stdin: &mut impl Read,
    paths: &Paths,
    cfg: &Config,
    engine: &dyn Engine,
) -> Result<()> {
    let fail =
        |what: &str, why: String| SezitError::new(what.to_string(), why, "Nothing was spoken");
    let mut raw = String::new();
    stdin
        .read_to_string(&mut raw)
        .map_err(|e| fail("Can't read hook input", e.to_string()))?;
    let input: HookInput = serde_json::from_str(&raw)
        .map_err(|e| fail("Hook input is not the expected JSON", e.to_string()))?;
    let last = input
        .last_assistant_message
        .filter(|t| !t.trim().is_empty());
    let jsonl = match read_transcript(&input.transcript_path) {
        Ok(t) => t,
        // The reply itself came with the hook, so it can still be read.
        Err(e) if last.is_some() => {
            log(paths, &format!("transcript not read: {e}"));
            String::new()
        }
        Err(e) => return Err(e),
    };
    let hint = crate::archive::SessionHint {
        session_id: input.session_id.clone(),
        cwd: input.cwd.as_ref().map(|c| c.to_string_lossy().into_owned()),
    };
    std::thread::scope(|scope| {
        // Beside the reading, not before it: macOS can hold up the first write
        // to a folder such as Documents until someone allows it.
        if cfg.archive_enabled && !jsonl.is_empty() {
            scope.spawn(|| {
                let full = settled(&input.transcript_path, &jsonl, last.as_deref());
                if let Err(e) = crate::archive::archive_transcript(paths, cfg, &hint, &full) {
                    log(paths, &format!("archive failed: {e}"));
                }
            });
        }
        read_aloud(
            paths,
            cfg,
            engine,
            reply_text(cfg, &jsonl, last.clone()).unwrap_or_default(),
        )
    })
}

fn read_aloud(paths: &Paths, cfg: &Config, engine: &dyn Engine, text: String) -> Result<()> {
    if text.trim().is_empty() {
        heard::record(paths, Outcome::Nothing);
        return Ok(());
    }

    let saved = create_private_dir(&paths.state_dir)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            write_atomic(&paths.last_reply, text.as_bytes(), 0o600).map_err(|e| e.to_string())
        });
    if let Err(e) = saved {
        log(paths, &format!("can't save last reply: {e}"));
    }

    if is_muted(paths) {
        heard::record(paths, Outcome::Muted);
        return Ok(());
    }
    // Before the reading, which can be stopped at any moment.
    let stood_in = cfg.engine == EngineKind::Kokoro && engine.name() == "say";
    heard::record(
        paths,
        if stood_in {
            Outcome::StoodIn
        } else {
            Outcome::Read
        },
    );
    speak_text(paths, engine, &text)
}

/// Last saved reply text, if there is a non-blank one.
pub fn last_reply(paths: &Paths) -> Option<String> {
    std::fs::read_to_string(&paths.last_reply)
        .ok()
        .filter(|t| !t.trim().is_empty())
}

/// Interrupt any reading, record this process as the speaker (so `stop` can
/// find it) and speak `text` with `engine`. Ignores the mute flag.
pub fn speak_text(paths: &Paths, engine: &dyn Engine, text: &str) -> Result<()> {
    let chunks = chunk(text, CHUNK_CHARS);
    if chunks.is_empty() {
        return Ok(());
    }

    let turn = TurnLock::take(paths);
    // A stale record we can't remove must not silence this reply.
    if let Err(e) = stop(paths) {
        log(
            paths,
            &format!("can't clear the previous speaker record: {e}"),
        );
    }
    let me = std::process::id();
    let record = process_start_time(me).map(|started| PidRecord { pid: me, started });
    if record.is_none() {
        log(
            paths,
            "can't determine own start time; reading can't be interrupted",
        );
    }
    if let Some(rec) = record {
        let written = serde_json::to_string(&rec)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                create_private_dir(&paths.state_dir)
                    .map_err(|e| e.to_string())
                    .and_then(|_| {
                        write_atomic(&pid_file(paths), s.as_bytes(), 0o600)
                            .map_err(|e| e.to_string())
                    })
            });
        if let Err(e) = written {
            log(paths, &format!("can't record speaker pid: {e}"));
        }
    }

    drop(turn);

    let result = engine.speak(&chunks);
    if record.is_some() && read_record(paths) == record {
        let _ = std::fs::remove_file(pid_file(paths));
    }
    result
}
