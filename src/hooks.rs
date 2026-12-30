//! Safe editing of Claude Code's `settings.json`: install/uninstall sezit's
//! hooks and find (and remove) other speech hooks. Library code: never prints.

use crate::error::{Result, SezitError};
use crate::migrate::OLD_NAME;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    pub added: Vec<String>,
    pub already_present: Vec<String>,
    pub backup: Option<PathBuf>,
    /// Hooks that ran Claudible, this app's old name, now run it.
    pub took_over: bool,
}

/// Position of one hook inside a settings file as read at scan time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRef {
    pub event: String,
    pub group_index: usize,
    pub hook_index: usize,
    pub command: String,
}

/// The program name in our hooks, and of our folders.
pub const NAME: &str = "sezit";

/// (event, subcommand, timeout seconds)
const OUR_HOOKS: [(&str, &str, u64); 2] = [("Stop", "speak", 10), ("UserPromptSubmit", "stop", 5)];

const FOREIGN_EXES: [&str; 5] = ["say", "afplay", "espeak", "espeak-ng", "spd-say"];

// ---------------------------------------------------------------- tokenizing

/// Minimal POSIX-ish word splitting: whitespace separates, single quotes are
/// literal, double quotes honor backslash escapes, bare backslash escapes.
/// Returns None on an unterminated quote.
fn split_words(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        ch => cur.push(ch),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            ch @ ('"' | '\\' | '$' | '`') => cur.push(ch),
                            ch => {
                                cur.push('\\');
                                cur.push(ch);
                            }
                        },
                        ch => cur.push(ch),
                    }
                }
            }
            '\\' => {
                in_word = true;
                cur.push(chars.next()?);
            }
            ch => {
                in_word = true;
                cur.push(ch);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    Some(out)
}

fn file_name_of(token: &str) -> &str {
    Path::new(token)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
}

/// The program in `command` if that is exactly `<path>/<program> speak|stop`.
fn speaker_hook(command: &str) -> Option<String> {
    let t = split_words(command).filter(|t| t.len() == 2)?;
    (t[1] == "speak" || t[1] == "stop").then(|| file_name_of(&t[0]).to_string())
}

/// True iff `command` is exactly `<path>/sezit speak|stop`, or the same under
/// the app's old name.
pub fn is_ours(command: &str) -> bool {
    speaker_hook(command).is_some_and(|p| p == NAME || p == OLD_NAME)
}

fn is_old(command: &str) -> bool {
    speaker_hook(command).is_some_and(|p| p == OLD_NAME)
}

/// Why Claude Code runs none of the hooks in the person's own settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// `disableAllHooks` is on in their settings.
    Off,
    /// Their organization allows only its own hooks.
    Organization,
}

/// Where an organization keeps Claude Code's settings on a Mac.
pub const MANAGED_DIR: &str = "/Library/Application Support/ClaudeCode";
const MANAGED_PROFILES: &str = "/Library/Managed Preferences";

fn is_true(doc: &Value, key: &str) -> bool {
    // Settings fetched from claude.ai are kept with some details around them.
    [Some(doc), doc.get("settings")]
        .into_iter()
        .flatten()
        .any(|d| d.get(key) == Some(&Value::Bool(true)))
}

/// Whether Claude Code is set not to run our hooks, going by the files on this
/// Mac. Only says so: an organization's setting is its own to change.
pub fn blocked(settings: &Path, managed: &Path) -> Option<Blocked> {
    let json =
        |p: &Path| -> Option<Value> { serde_json::from_str(&fs::read_to_string(p).ok()?).ok() };
    let mut theirs: Vec<Value> = Vec::new();
    theirs.extend(json(&managed.join("managed-settings.json")));
    for e in fs::read_dir(managed.join("managed-settings.d"))
        .into_iter()
        .flatten()
        .flatten()
    {
        theirs.extend(json(&e.path()));
    }
    theirs.extend(
        settings
            .parent()
            .and_then(|d| json(&d.join("remote-settings.json"))),
    );
    if theirs
        .iter()
        .any(|d| is_true(d, "allowManagedHooksOnly") || is_true(d, "disableAllHooks"))
    {
        return Some(Blocked::Organization);
    }
    json(settings)
        .filter(|d| is_true(d, "disableAllHooks"))
        .map(|_| Blocked::Off)
}

/// The same for a configuration profile, which only `plutil` can read.
pub fn blocked_by_profile() -> bool {
    let name = "com.anthropic.claudecode.plist";
    let root = Path::new(MANAGED_PROFILES);
    let mut plists = vec![root.join(name)];
    if let Some(user) = std::env::var_os("USER") {
        plists.push(root.join(user).join(name));
    }
    plists.iter().filter(|p| p.is_file()).any(|p| {
        std::process::Command::new(crate::tools::system("/usr/bin/plutil"))
            .args(["-convert", "json", "-o", "-"])
            .arg(p)
            .output()
            .ok()
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
            .is_some_and(|d| is_true(&d, "allowManagedHooksOnly") || is_true(&d, "disableAllHooks"))
    })
}

/// True if Claude Code still runs Claudible.
pub fn has_old_hooks(settings: &Path) -> bool {
    let mut found = false;
    if let Ok(Some(doc)) = load(settings) {
        for_each_hook(&doc, |_, _, _, cmd| found |= is_old(cmd));
    }
    found
}

fn is_foreign_speaker(command: &str) -> bool {
    if is_ours(command) {
        return false;
    }
    if command.contains("speak.py") {
        return true;
    }
    let first = match split_words(command) {
        Some(t) => t.into_iter().next(),
        None => command.split_whitespace().next().map(str::to_string),
    };
    first.is_some_and(|f| FOREIGN_EXES.contains(&file_name_of(&f)))
}

fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:@%+=,~".contains(c));
    if safe {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

// ---------------------------------------------------------------- file access

/// The copy of `settings` that the program called `name` keeps.
pub fn backup_path(settings: &Path, name: &str) -> PathBuf {
    let mut s = settings.as_os_str().to_os_string();
    s.push(format!(".{name}-bak"));
    PathBuf::from(s)
}

fn bak_path(settings: &Path) -> PathBuf {
    backup_path(settings, NAME)
}

fn io_err(what: &str, path: &Path, e: std::io::Error) -> SezitError {
    SezitError::new(
        format!("{what} {}", path.display()),
        e.to_string(),
        "Check the path exists and is writable, then retry",
    )
}

fn bad_settings(path: &Path, why: impl Into<String>) -> SezitError {
    SezitError::new(
        format!("Cannot read Claude Code settings {}", path.display()),
        why,
        "Fix the file by hand (it must be plain JSON, no comments); sezit left it untouched",
    )
}

/// Parse the settings file. `Ok(None)` when it does not exist.
fn load(settings: &Path) -> Result<Option<Map<String, Value>>> {
    let text = match fs::read_to_string(settings) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err("Cannot read", settings, e)),
    };
    if text.trim().is_empty() {
        return Ok(Some(Map::new()));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| bad_settings(settings, format!("it is not valid JSON ({e})")))?;
    let Value::Object(map) = v else {
        return Err(bad_settings(settings, "the top level is not a JSON object"));
    };
    match map.get("hooks") {
        None => {}
        Some(Value::Object(h)) => {
            for (event, val) in h {
                if !val.is_array() {
                    return Err(bad_settings(
                        settings,
                        format!("hooks.{event} is not an array"),
                    ));
                }
            }
        }
        Some(_) => return Err(bad_settings(settings, "\"hooks\" is not an object")),
    }
    Ok(Some(map))
}

/// Copy the existing file to `<settings>.sezit-bak` unless one exists.
fn ensure_backup(settings: &Path) -> Result<Option<PathBuf>> {
    let bak = bak_path(settings);
    if bak.exists() {
        return Ok(Some(bak));
    }
    if !settings.exists() {
        return Ok(None);
    }
    use std::os::unix::fs::PermissionsExt;
    let fail = |e| io_err("Cannot write backup", &bak, e);
    let bytes = fs::read(settings).map_err(fail)?;
    let mode = fs::metadata(settings).map_err(fail)?.permissions().mode() & 0o7777;
    // Whole or not at all: a cut-off copy would later pass for the original.
    crate::fsutil::write_atomic(&bak, &bytes, mode).map_err(fail)?;
    Ok(Some(bak))
}

/// Atomic replace (temp in same dir + rename) through symlinks. The temp is
/// created with the original file's mode (0600 for a new file), so a private
/// settings file is never briefly world-readable.
fn write_bytes(settings: &Path, bytes: &[u8]) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let target = fs::canonicalize(settings).unwrap_or_else(|_| settings.to_path_buf());
    if let Some(d) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(d).map_err(|e| io_err("Cannot create directory", d, e))?;
    }
    let mode = fs::metadata(&target)
        .map(|m| m.permissions().mode() & 0o7777)
        .unwrap_or(0o600);
    crate::fsutil::write_atomic(&target, bytes, mode)
        .map_err(|e| io_err("Cannot write", &target, e))
}

fn write_doc(settings: &Path, doc: &Map<String, Value>) -> Result<()> {
    let mut text = serde_json::to_string_pretty(doc).map_err(|e| {
        SezitError::new(
            "Cannot serialize settings",
            e.to_string(),
            "Report this bug",
        )
    })?;
    text.push('\n');
    write_bytes(settings, text.as_bytes())
}

// ---------------------------------------------------------------- doc helpers

fn hook_command(h: &Value) -> Option<&str> {
    h.get("command").and_then(Value::as_str)
}

/// Visit every (event, group_index, hook_index, command) in document order.
fn for_each_hook(doc: &Map<String, Value>, mut f: impl FnMut(&str, usize, usize, &str)) {
    let Some(Value::Object(events)) = doc.get("hooks") else {
        return;
    };
    for (event, groups) in events {
        let Some(groups) = groups.as_array() else {
            continue;
        };
        for (gi, g) in groups.iter().enumerate() {
            let Some(hs) = g.get("hooks").and_then(Value::as_array) else {
                continue;
            };
            for (hi, h) in hs.iter().enumerate() {
                if let Some(c) = hook_command(h) {
                    f(event, gi, hi, c);
                }
            }
        }
    }
}

/// Visit the command of every hook of one event, for changing in place.
fn for_each_hook_mut(doc: &mut Map<String, Value>, event: &str, mut f: impl FnMut(&mut String)) {
    let groups = doc
        .get_mut("hooks")
        .and_then(|h| h.get_mut(event))
        .and_then(Value::as_array_mut);
    for g in groups.into_iter().flatten() {
        let hooks = g.get_mut("hooks").and_then(Value::as_array_mut);
        for h in hooks.into_iter().flatten() {
            if let Some(Value::String(cmd)) = h.get_mut("command") {
                f(cmd);
            }
        }
    }
}

/// The programs sezit's own hooks run.
pub fn our_programs(settings: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(Some(doc)) = load(settings) {
        for_each_hook(&doc, |_, _, _, cmd| {
            if is_ours(cmd) {
                out.extend(split_words(cmd).and_then(|t| t.into_iter().next().map(PathBuf::from)));
            }
        });
    }
    out
}

/// Remove hooks at the given (event, group, hook) positions, then prune the
/// groups/events/`hooks` object that this emptied. Positions must be valid.
fn remove_positions(doc: &mut Map<String, Value>, mut pos: Vec<(String, usize, usize)>) {
    pos.sort();
    pos.dedup();
    pos.reverse(); // descending: earlier removals never shift later ones
    let Some(Value::Object(events)) = doc.get_mut("hooks") else {
        return;
    };
    let mut touched: Vec<(String, usize)> = Vec::new();
    for (event, gi, hi) in &pos {
        if let Some(hs) = events
            .get_mut(event)
            .and_then(Value::as_array_mut)
            .and_then(|gs| gs.get_mut(*gi))
            .and_then(|g| g.get_mut("hooks"))
            .and_then(Value::as_array_mut)
        {
            if *hi < hs.len() {
                hs.remove(*hi);
            }
        }
        if touched.last() != Some(&(event.clone(), *gi)) {
            touched.push((event.clone(), *gi));
        }
    }
    let mut touched_events: Vec<String> = Vec::new();
    for (event, gi) in &touched {
        // `touched` is in descending group order per event.
        if let Some(gs) = events.get_mut(event).and_then(Value::as_array_mut) {
            let empty = gs
                .get(*gi)
                .and_then(|g| g.get("hooks"))
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty);
            if empty {
                gs.remove(*gi);
            }
        }
        if !touched_events.contains(event) {
            touched_events.push(event.clone());
        }
    }
    for event in touched_events {
        let empty = events
            .get(&event)
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty);
        if empty {
            events.shift_remove(&event);
        }
    }
    if events.is_empty() {
        doc.shift_remove("hooks");
    }
}

// ---------------------------------------------------------------- public API

/// Add sezit's Stop and UserPromptSubmit hooks, idempotently. Hooks that
/// point to another copy of sezit, or to Claudible, are pointed to `bin`.
pub fn install(settings: &Path, bin: &Path) -> Result<InstallReport> {
    let existed = settings.exists();
    let mut doc = load(settings)?.unwrap_or_default();
    let bin_str = bin.to_string_lossy();
    let mut added = Vec::new();
    let mut already_present = Vec::new();
    let mut repaired = false;
    let mut took_over = false;

    for (event, sub, timeout) in OUR_HOOKS {
        let command = format!("{} {}", shell_quote(&bin_str), sub);
        let mut present = false;
        for_each_hook_mut(&mut doc, event, |cmd| {
            if is_ours(cmd) && split_words(cmd).is_some_and(|t| t[1] == sub) {
                present = true;
                // Left by a copy that has moved since, or by Claudible.
                if *cmd != command {
                    took_over |= is_old(cmd);
                    *cmd = command.clone();
                    repaired = true;
                }
            }
        });
        if present {
            // One is enough: with two, every reply is read twice.
            let mut same = Vec::new();
            for_each_hook(&doc, |ev, g, h, cmd| {
                if ev == event && cmd == command {
                    same.push((ev.to_string(), g, h));
                }
            });
            if same.len() > 1 {
                remove_positions(&mut doc, same.split_off(1));
                repaired = true;
            }
            already_present.push(event.to_string());
            continue;
        }
        let hook = json!({
            "type": "command",
            "command": command,
            "timeout": timeout,
        });
        let hooks = doc
            .entry("hooks")
            .or_insert_with(|| Value::Object(Map::new()));
        let Some(events) = hooks.as_object_mut() else {
            unreachable!("validated by load")
        };
        let groups = events
            .entry(event)
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(a) = groups.as_array_mut() {
            a.push(json!({ "hooks": [hook] }));
        }
        added.push(event.to_string());
    }

    if added.is_empty() && !repaired {
        let bak = bak_path(settings);
        return Ok(InstallReport {
            added,
            already_present,
            backup: bak.exists().then_some(bak),
            took_over,
        });
    }
    // A copy with Claudible's hooks in it is not how things were before us.
    let backup = if existed && !took_over {
        ensure_backup(settings)?
    } else {
        None
    };
    write_doc(settings, &doc)?;
    let backup = backup.or_else(|| Some(bak_path(settings)).filter(|b| b.exists()));
    Ok(InstallReport {
        added,
        already_present,
        backup,
        took_over,
    })
}

/// Remove sezit's hooks, or restore the pristine backup byte-for-byte.
pub fn uninstall(settings: &Path, restore_backup: bool) -> Result<()> {
    if restore_backup {
        let bak = bak_path(settings);
        if !bak.exists() {
            return Err(SezitError::new(
                "Cannot restore the settings backup",
                format!("{} does not exist", bak.display()),
                "Run uninstall without the restore option to remove only sezit's hooks",
            ));
        }
        let bytes = fs::read(&bak).map_err(|e| io_err("Cannot read backup", &bak, e))?;
        if !bytes.is_empty() && serde_json::from_slice::<Value>(&bytes).is_err() {
            return Err(SezitError::new(
                "Cannot restore the settings backup",
                format!("{} is not valid JSON", bak.display()),
                "Run uninstall without the restore option to remove only sezit's hooks",
            ));
        }
        return write_bytes(settings, &bytes);
    }
    let Some(mut doc) = load(settings)? else {
        return Ok(());
    };
    let mut pos = Vec::new();
    for_each_hook(&doc, |ev, g, h, cmd| {
        if is_ours(cmd) {
            pos.push((ev.to_string(), g, h));
        }
    });
    if pos.is_empty() {
        return Ok(());
    }
    remove_positions(&mut doc, pos);
    write_doc(settings, &doc)
}

/// Read-only scan for other text-to-speech hooks (speak.py, say, afplay, ...).
pub fn find_foreign_speakers(settings: &Path) -> Result<Vec<HookRef>> {
    let Some(doc) = load(settings)? else {
        return Ok(Vec::new());
    };
    let mut refs = Vec::new();
    for_each_hook(&doc, |ev, g, h, cmd| {
        if is_foreign_speaker(cmd) {
            refs.push(HookRef {
                event: ev.to_string(),
                group_index: g,
                hook_index: h,
                command: cmd.to_string(),
            });
        }
    });
    Ok(refs)
}

/// Remove exactly the referenced hooks, after backing the file up.
pub fn remove_hooks(settings: &Path, refs: &[HookRef]) -> Result<()> {
    if refs.is_empty() {
        return Ok(());
    }
    let Some(mut doc) = load(settings)? else {
        return Err(SezitError::new(
            "Cannot remove hooks",
            format!("{} does not exist", settings.display()),
            "Re-run the scan; the settings file changed",
        ));
    };
    for r in refs {
        let current = doc
            .get("hooks")
            .and_then(|h| h.get(&r.event))
            .and_then(Value::as_array)
            .and_then(|gs| gs.get(r.group_index))
            .and_then(|g| g.get("hooks"))
            .and_then(Value::as_array)
            .and_then(|hs| hs.get(r.hook_index))
            .and_then(hook_command);
        if current != Some(r.command.as_str()) {
            return Err(SezitError::new(
                format!(
                    "Cannot remove hook {}[{}][{}] from {}",
                    r.event,
                    r.group_index,
                    r.hook_index,
                    settings.display()
                ),
                "the hook there no longer matches what was scanned (the file changed)",
                "Re-run the scan and confirm again; nothing was modified",
            ));
        }
    }
    let pos = refs
        .iter()
        .map(|r| (r.event.clone(), r.group_index, r.hook_index))
        .collect();
    remove_positions(&mut doc, pos);
    ensure_backup(settings)?;
    write_doc(settings, &doc)
}
