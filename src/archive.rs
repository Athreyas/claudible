//! Markdown transcript archive (spec 5.8). Local only; best-effort.

use crate::config::Config;
use crate::log::log;
use crate::paths::Paths;
use crate::transcript::{self, Role, Turn};
use crate::{ClaudibleError, Result};
use serde::{Deserialize, Serialize};
use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

const MAX_NAME: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    pub project: String,
    /// UTC timestamp like `2026-12-14T21:05:09Z`; its date names the file.
    pub started: String,
}

/// Session facts from the (untrusted) hook payload.
#[derive(Debug, Clone, Default)]
pub struct SessionHint {
    pub session_id: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct State {
    offset: usize,
    file: PathBuf,
    started: String,
}

/// Restrict to `[A-Za-z0-9._-]`, never hidden/`.`/`..`, capped length.
fn sanitize(raw: &str, fallback: &str) -> String {
    let mapped: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = mapped.trim_start_matches(['.', '-']);
    let capped: String = trimmed.chars().take(MAX_NAME).collect();
    if capped.is_empty() {
        fallback.to_string()
    } else {
        capped
    }
}

fn project_name(cwd: Option<&str>) -> String {
    let base = cwd
        .and_then(|c| Path::new(c).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    sanitize(base, "unknown-project")
}

fn fail(what: &str, why: impl std::fmt::Display, fix: &str) -> ClaudibleError {
    ClaudibleError::new(what.to_string(), why.to_string(), fix.to_string())
}

fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_utc(secs)
}

fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn file_for(cfg: &Config, session: &SessionInfo) -> Result<PathBuf> {
    let date = sanitize(
        session.started.get(..10).unwrap_or("0000-00-00"),
        "0000-00-00",
    );
    let project = sanitize(&session.project, "unknown-project");
    let id = sanitize(&session.id, "unknown-session");
    let path = cfg
        .archive_dir
        .join(project)
        .join(format!("{date}-{id}.md"));
    check_inside(&cfg.archive_dir, &path)?;
    Ok(path)
}

fn check_inside(root: &Path, path: &Path) -> Result<()> {
    // A relative root would resolve against the hook's cwd (the user's project).
    let ok = root.is_absolute()
        && path.starts_with(root)
        && path
            .strip_prefix(root)
            .map(|rel| rel.components().all(|c| matches!(c, Component::Normal(_))))
            .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err(fail(
            "Refusing to write outside the archive directory",
            path.display(),
            "Check archive_dir and the session metadata",
        ))
    }
}

fn mkdir_private(dir: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

fn render(turns: &[Turn]) -> String {
    let mut out = String::new();
    for t in turns {
        out.push_str(match t.role {
            Role::User => "## User\n\n",
            Role::Assistant => "## Assistant\n\n",
        });
        let text = t.text.trim_end();
        if !text.is_empty() {
            out.push_str(text);
            out.push_str("\n\n");
        }
        for call in &t.tool_calls {
            let one: String = call.split_whitespace().collect::<Vec<_>>().join(" ");
            out.push_str(&format!("*Tool: {one}*\n"));
        }
        if !t.tool_calls.is_empty() {
            out.push('\n');
        }
    }
    out
}

/// Append turns to this session's markdown file, creating it (with
/// frontmatter) on first use. Does nothing when disabled or given no turns.
pub fn append_turns(
    _paths: &Paths,
    cfg: &Config,
    session: &SessionInfo,
    turns: &[Turn],
) -> Result<()> {
    if !cfg.archive_enabled || turns.is_empty() {
        return Ok(());
    }
    let file = file_for(cfg, session)?;
    append_to(cfg, &file, session, turns, None)
}

/// Append to an already-chosen (containment-checked) file.
fn append_to(
    cfg: &Config,
    file: &Path,
    session: &SessionInfo,
    turns: &[Turn],
    note: Option<&str>,
) -> Result<()> {
    check_inside(&cfg.archive_dir, file)?;
    let dir = file.parent().unwrap_or(&cfg.archive_dir);
    let fix = "Check that archive_dir is a writable directory (claudible config)";
    mkdir_private(dir).map_err(|e| {
        fail(
            "Can't create the archive directory",
            format!("{}: {e}", dir.display()),
            fix,
        )
    })?;
    let open = |create_new: bool| {
        let mut o = OpenOptions::new();
        o.append(true).mode(0o600);
        if create_new {
            o.create_new(true);
        }
        o.open(file)
    };
    let write_err = |e: std::io::Error| {
        fail(
            "Can't write the transcript archive",
            format!("{}: {e}", file.display()),
            fix,
        )
    };
    let mut body = String::new();
    let mut f = match open(true) {
        Ok(f) => {
            body.push_str(&format!(
                "---\nsession: {}\nproject: {}\nstarted: {}\nsource: claude-code\n---\n\n",
                sanitize(&session.id, "unknown-session"),
                sanitize(&session.project, "unknown-project"),
                session.started.replace(['\n', '\r'], " ")
            ));
            f
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            open(false).map_err(write_err)?
        }
        Err(e) => return Err(write_err(e)),
    };
    if let Some(n) = note {
        body.push_str(&format!("{n}\n\n"));
    }
    body.push_str(&render(turns));
    f.write_all(body.as_bytes()).map_err(write_err)
}

fn state_file(paths: &Paths, id: &str) -> PathBuf {
    paths.state_dir.join("archive").join(format!("{id}.json"))
}

fn write_state(path: &Path, state: &State) -> Result<()> {
    let fix = "Check that the state directory is writable";
    let e = |e: &dyn std::fmt::Display| {
        fail(
            "Can't save archive progress",
            format!("{}: {e}", path.display()),
            fix,
        )
    };
    if let Some(p) = path.parent() {
        mkdir_private(p).map_err(|x| e(&x))?;
    }
    let json = serde_json::to_string(state).map_err(|x| e(&x))?;
    crate::fsutil::write_atomic(path, json.as_bytes(), 0o600).map_err(|x| e(&x))
}

/// Incrementally archive new turns from the transcript. The saved offset only
/// advances after the append succeeds.
pub fn archive_transcript(
    paths: &Paths,
    cfg: &Config,
    hint: &SessionHint,
    jsonl: &str,
) -> Result<()> {
    archive_transcript_at(paths, cfg, hint, jsonl, &now_utc())
}

/// Like [`archive_transcript`] with an injected "now" (tests).
pub fn archive_transcript_at(
    paths: &Paths,
    cfg: &Config,
    hint: &SessionHint,
    jsonl: &str,
    now: &str,
) -> Result<()> {
    if !cfg.archive_enabled {
        return Ok(());
    }
    let id = sanitize(hint.session_id.as_deref().unwrap_or(""), "unknown-session");
    let sfile = state_file(paths, &id);
    let session = SessionInfo {
        id,
        project: project_name(hint.cwd.as_deref()),
        started: now.to_string(),
    };
    let saved = match std::fs::read_to_string(&sfile) {
        Ok(text) => match serde_json::from_str::<State>(&text) {
            Ok(st) if check_inside(&cfg.archive_dir, &st.file).is_ok() => Some(st),
            _ => return skip_corrupt_state(paths, cfg, &sfile, session, jsonl),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return skip_corrupt_state(paths, cfg, &sfile, session, jsonl),
    };
    let total_lines = jsonl.lines().count();
    let mut offset = saved.as_ref().map_or(0, |s| s.offset);
    let mut note = None;
    if offset > total_lines {
        log(
            paths,
            &format!(
                "archive: transcript for session {} shrank ({total_lines} < {offset} lines); restarting",
                session.id
            ),
        );
        offset = 0;
        note = Some("*Transcript restarted*");
    }
    let (turns, total) = transcript::turns_from(jsonl, offset);
    if turns.is_empty() {
        return Ok(());
    }
    let (file, started) = match saved {
        Some(s) => (s.file, s.started),
        None => (file_for(cfg, &session)?, session.started.clone()),
    };
    let session = SessionInfo { started, ..session };
    append_to(cfg, &file, &session, &turns, note)?;
    write_state(
        &sfile,
        &State {
            offset: total,
            file,
            started: session.started,
        },
    )
}

/// The saved state is unreadable or unsafe: set it aside, skip what the
/// transcript already holds (never duplicate), and start fresh from here.
fn skip_corrupt_state(
    paths: &Paths,
    cfg: &Config,
    sfile: &Path,
    session: SessionInfo,
    jsonl: &str,
) -> Result<()> {
    let aside = PathBuf::from(format!("{}.corrupt", sfile.display()));
    log(
        paths,
        &format!(
            "archive: state file {} is corrupt or unsafe; moved to {} and skipping existing transcript lines",
            sfile.display(),
            aside.display()
        ),
    );
    let _ = std::fs::remove_file(&aside);
    let _ = std::fs::rename(sfile, &aside);
    let file = file_for(cfg, &session)?;
    write_state(
        sfile,
        &State {
            offset: jsonl.lines().count(),
            file,
            started: session.started,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_format() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_781_471_109), "2026-06-14T21:05:09Z");
    }
}
