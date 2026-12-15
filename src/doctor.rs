use crate::config::{Config, EngineKind};
use crate::paths::Paths;
use crate::{hooks, login_item, setup};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub fix: Option<String>,
}

fn check(name: &str, ok: bool, fix: &str) -> Check {
    Check {
        name: name.to_string(),
        ok,
        fix: (!ok).then(|| fix.to_string()),
    }
}

/// True if `path`, or its nearest existing ancestor when missing, is writable.
fn writable_or_creatable(path: &Path) -> bool {
    let mut p = path;
    while !p.exists() {
        match p.parent() {
            Some(parent) => p = parent,
            None => return false,
        }
    }
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    // SAFETY: c is a valid NUL-terminated path.
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

/// Events (Stop/UserPromptSubmit) that already carry a claudible hook.
fn our_events(settings: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(settings) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Some(events) = doc.get("hooks").and_then(|h| h.as_object()) else {
        return out;
    };
    for (event, groups) in events {
        let found = groups.as_array().into_iter().flatten().any(|g| {
            g.get("hooks").and_then(|h| h.as_array()).is_some_and(|hs| {
                hs.iter().any(|h| {
                    h.get("command")
                        .and_then(|c| c.as_str())
                        .is_some_and(hooks::is_ours)
                })
            })
        });
        if found {
            out.push(event.clone());
        }
    }
    out
}

pub fn doctor(paths: &Paths) -> Vec<Check> {
    let mut out = Vec::new();
    out.push(check(
        "Supported platform (Apple Silicon Mac)",
        setup::is_supported_platform(),
        "claudible v0.1 supports Apple Silicon Macs only; the system voice may still work elsewhere",
    ));

    let scan = hooks::find_foreign_speakers(&paths.claude_settings);
    let broken = scan
        .as_ref()
        .err()
        .map(|e| format!("{}: {}. {}", e.what, e.why, e.fix));
    let events = if broken.is_some() {
        Vec::new()
    } else {
        our_events(&paths.claude_settings)
    };
    for (event, label) in [
        ("Stop", "Stop hook installed"),
        ("UserPromptSubmit", "UserPromptSubmit hook installed"),
    ] {
        let ok = events.iter().any(|e| e == event);
        let fix = broken
            .clone()
            .unwrap_or_else(|| "Run `claudible setup`".to_string());
        out.push(check(label, ok, &fix));
    }

    out.push(check(
        "settings.json writable",
        writable_or_creatable(&paths.claude_settings),
        &format!(
            "Run `chmod u+w {}` (or fix the folder's permissions)",
            paths.claude_settings.display()
        ),
    ));
    for (label, dir) in [
        ("Config folder writable", &paths.config_dir),
        ("State folder writable", &paths.state_dir),
    ] {
        out.push(check(
            label,
            writable_or_creatable(dir),
            &format!("Run `chmod u+w {}`", dir.display()),
        ));
    }
    out.push(check(
        "System voice (/usr/bin/say) found",
        Path::new("/usr/bin/say").exists(),
        "Install or restore macOS's say command (/usr/bin/say)",
    ));

    match scan {
        Ok(refs) => out.push(check(
            "No other speakers that would double-read",
            refs.is_empty(),
            "Run `claudible setup` and accept the removal of the other speaker hooks",
        )),
        Err(_) => out.push(check(
            "No other speakers that would double-read",
            false,
            broken.as_deref().unwrap_or(""),
        )),
    }

    if Config::load(paths).is_ok_and(|c| c.engine == EngineKind::Kokoro) {
        let has_espeak = crate::engine::kokoro::phonemize::find_espeak().is_some();
        out.push(check(
            "espeak-ng found",
            has_espeak,
            "Run `brew install espeak-ng`",
        ));
        out.push(check(
            "Kokoro model installed",
            crate::models::is_installed(paths),
            "run: claudible kokoro install",
        ));
    }

    let running = crate::menubar::lock::is_held(paths);
    out.push(Check {
        name: if running {
            "Menu-bar app running (informational)".to_string()
        } else {
            "Menu-bar app not running (informational)".to_string()
        },
        ok: true,
        fix: None,
    });

    let enabled = login_item::is_enabled(&paths.launch_agents);
    out.push(Check {
        name: if enabled {
            "Login item enabled (informational)".to_string()
        } else {
            "Login item not enabled (informational)".to_string()
        },
        ok: true,
        fix: None,
    });
    out
}
