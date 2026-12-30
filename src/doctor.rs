use crate::config::{Config, EngineKind};
use crate::heard::{self, Outcome};
use crate::models::ModelInstaller;
use crate::paths::Paths;
use crate::{hooks, login_item, setup, Result};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub fix: Option<String>,
    /// What `repair` can do about it, once the person says yes.
    pub repair: Option<Repair>,
}

/// Something that can be put right from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repair {
    /// Point Claude Code to this copy.
    Hooks,
    /// Take over from Claudible.
    OldName,
    /// Reset the settings that can't be used.
    Settings,
    /// Have Homebrew install espeak-ng, or install it anew.
    Espeak,
    /// Download the natural voices.
    Voices,
}

impl Repair {
    /// The question to ask first.
    pub fn question(self) -> &'static str {
        match self {
            Repair::Hooks => "Connect Claude Code to this copy of sezit?",
            Repair::OldName => "Move your Claudible settings, voices and hooks over?",
            Repair::Settings => "Reset the settings that can't be used, and keep the rest?",
            Repair::Espeak => "Have Homebrew install espeak-ng?",
            Repair::Voices => "Download the natural voices (about 350 MB)?",
        }
    }

    /// What pressing "Fix" does, for the line beside that button.
    pub fn promise(self) -> &'static str {
        match self {
            Repair::Hooks => "Fix connects Claude Code to this copy.",
            Repair::OldName => "Fix moves your settings, voices and hooks over.",
            Repair::Settings => "Fix resets what can't be used and keeps the rest.",
            Repair::Espeak => "Fix has Homebrew install espeak-ng.",
            Repair::Voices => "Fix downloads the natural voices, about 350 MB.",
        }
    }

    pub fn run(self, paths: &Paths, bin: &Path, installer: &dyn ModelInstaller) -> Result<()> {
        match self {
            Repair::Hooks | Repair::OldName => connect(paths, bin, &login_item::RealLaunchCtl),
            Repair::Settings => Config::repair(paths).map(|_| ()),
            Repair::Espeak => crate::helper::install(paths, installer, None),
            Repair::Voices => installer.install(paths, &mut |_, _| {}),
        }
    }
}

/// Make `bin` the copy that everything runs: Claude Code's hooks and, if it is
/// on, the login item. Takes over from Claudible first. What could not be moved
/// is an error, though the rest is done.
pub fn connect(paths: &Paths, bin: &Path, ctl: &dyn login_item::LaunchCtl) -> Result<()> {
    let moved = crate::migrate::run(paths, bin, ctl);
    let _ = Config::repair(paths);
    let ours = hooks::our_programs(&paths.claude_settings);
    hooks::install(&paths.claude_settings, bin)?;
    // Only a new connection has everything still to show.
    if ours.is_empty() || ours.iter().any(|p| p != bin) {
        heard::forget(paths);
    }
    if login_item::is_enabled(&paths.launch_agents) {
        login_item::add(&paths.launch_agents, bin)?;
    }
    match moved.and_then(|m| m.problems.into_iter().next()) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

fn check(name: &str, ok: bool, fix: &str) -> Check {
    Check {
        name: name.to_string(),
        ok,
        fix: (!ok).then(|| fix.to_string()),
        repair: None,
    }
}

impl Check {
    fn with(mut self, repair: Repair) -> Check {
        self.repair = (!self.ok).then_some(repair);
        self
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

/// Events (Stop/UserPromptSubmit) that already carry a sezit hook.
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

/// Whether Claude Code runs both of our hooks.
pub fn connected(settings: &Path) -> bool {
    let events = our_events(settings);
    ["Stop", "UserPromptSubmit"]
        .iter()
        .all(|e| events.iter().any(|x| x == e))
}

/// The program the natural voices need, and what to do if it doesn't work.
fn espeak_check() -> Check {
    use crate::engine::kokoro::phonemize::{espeak, Espeak};
    let brew = crate::deps::find_brew();
    let fix = format!("Run `{}`", crate::deps::espeak_command());
    let name = match espeak() {
        Espeak::Ready(bin) => {
            return check(&format!("espeak-ng works ({})", bin.display()), true, "")
        }
        Espeak::Missing => "espeak-ng found".to_string(),
        Espeak::Broken(bin, why) => format!("espeak-ng works ({}: {why})", bin.display()),
    };
    if brew.is_some() {
        check(&name, false, &fix).with(Repair::Espeak)
    } else {
        check(
            &name,
            false,
            &format!("Install Homebrew from https://brew.sh, then: {fix}"),
        )
    }
}

/// Whether the Mac itself is silent. Unknown counts as on.
fn sound_is_off() -> bool {
    std::process::Command::new(crate::tools::system("/usr/bin/osascript"))
        .args(["-e", "get volume settings"])
        .output()
        .is_ok_and(|o| {
            let s = String::from_utf8_lossy(&o.stdout);
            s.contains("output muted:true") || s.contains("output volume:0,")
        })
}

fn last_reply_line(paths: &Paths) -> String {
    match heard::last(paths).map(|h| h.outcome) {
        None => "No reply from Claude Code yet: ask it something, and restart sessions that were open before setup".to_string(),
        Some(Outcome::Read) => "The last reply from Claude Code was read aloud".to_string(),
        Some(Outcome::StoodIn) => {
            "The last reply from Claude Code was read aloud in the Mac's own voice, not the natural one".to_string()
        }
        Some(Outcome::Muted) => "The last reply from Claude Code came while muted".to_string(),
        Some(Outcome::Nothing) => {
            "The last reply from Claude Code had nothing to read aloud".to_string()
        }
        Some(Outcome::Failed(why)) => {
            format!("The last reply from Claude Code could not be read: {why}")
        }
    }
}

pub fn doctor(paths: &Paths) -> Vec<Check> {
    crate::engine::kokoro::phonemize::ask_again();
    let mut out = Vec::new();
    out.push(check(
        "Supported platform (Apple Silicon Mac)",
        setup::is_supported_platform(),
        "sezit v0.1 supports Apple Silicon Macs only; the system voice may still work elsewhere",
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
            .unwrap_or_else(|| "Run `sezit setup`".to_string());
        let c = check(label, ok, &fix);
        out.push(if broken.is_some() {
            c
        } else {
            c.with(Repair::Hooks)
        });
    }

    let blocked = hooks::blocked(&paths.claude_settings, Path::new(hooks::MANAGED_DIR))
        .or_else(|| hooks::blocked_by_profile().then_some(hooks::Blocked::Organization));
    match blocked {
        Some(hooks::Blocked::Organization) => out.push(check(
            "Claude Code runs your own hooks",
            false,
            "Your organization's settings only allow its own hooks, so Claude Code can't run sezit. Whoever manages Claude Code there can allow it",
        )),
        Some(hooks::Blocked::Off) => out.push(check(
            "Claude Code runs your own hooks",
            false,
            &format!(
                "Take `disableAllHooks` out of {}",
                paths.claude_settings.display()
            ),
        )),
        None => {}
    }

    let missing: Vec<_> = hooks::our_programs(&paths.claude_settings)
        .into_iter()
        .filter(|p| p.is_absolute() && !p.exists())
        .collect();
    if let Some(gone) = missing.first() {
        out.push(
            check(
                &format!("Hooks run a program that is gone ({})", gone.display()),
                false,
                "Run `sezit setup` to point them to this copy",
            )
            .with(Repair::Hooks),
        );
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

    if sound_is_off() {
        out.push(check(
            "This Mac's sound is on",
            false,
            "Turn the volume up, or unmute it",
        ));
    }

    match scan {
        Ok(refs) => out.push(check(
            "No other speakers that would double-read",
            refs.is_empty(),
            "Run `sezit setup` and accept the removal of the other speaker hooks",
        )),
        Err(_) => out.push(check(
            "No other speakers that would double-read",
            false,
            broken.as_deref().unwrap_or(""),
        )),
    }

    if crate::migrate::is_needed(paths) {
        out.push(
            check(
                "Moved over from Claudible, Sezit's old name",
                false,
                "Run `sezit setup`: it moves your settings, voices and hooks",
            )
            .with(Repair::OldName),
        );
    }

    let config = Config::load(paths);
    if let Err(e) = &config {
        // Until it is fixed, every setting is back at its default.
        out.push(
            check(
                "Settings file readable",
                false,
                &format!("{}: {}. {}", e.what, e.why, e.fix),
            )
            .with(Repair::Settings),
        );
    }
    if let Some(v) = config.as_ref().ok().map(|c| &c.kokoro_voice) {
        let natural = crate::menubar::voices::kokoro_voices(paths, true);
        if !natural.is_empty() && !natural.contains(v) {
            out.push(
                check(
                    &format!("Natural voice \"{v}\" exists"),
                    false,
                    "Pick another under Voice in the menu, or run `sezit voices`",
                )
                .with(Repair::Settings),
            );
        }
    }
    if let Some(v) = config.as_ref().ok().and_then(|c| c.voice.as_ref()) {
        if !crate::menubar::voices::say_voice_exists(v) {
            out.push(
                check(
                    &format!("System voice \"{v}\" installed"),
                    false,
                    "Pick another under Voice in the menu, or run `sezit voices`",
                )
                .with(Repair::Settings),
            );
        }
    }
    if config.is_ok_and(|c| c.engine == EngineKind::Kokoro) {
        out.push(espeak_check());
        out.push(
            check(
                "Kokoro model installed",
                crate::models::is_installed(paths),
                "run: sezit kokoro install",
            )
            .with(Repair::Voices),
        );
    }

    if crate::mute::is_muted(paths) {
        out.push(Check {
            name: "Muted: replies are not read; `sezit unmute` (informational)".to_string(),
            ok: true,
            fix: None,
            repair: None,
        });
    }
    out.push(Check {
        name: format!("{} (informational)", last_reply_line(paths)),
        ok: true,
        fix: None,
        repair: None,
    });
    let running = crate::menubar::lock::is_held(paths);
    out.push(Check {
        name: if running {
            "Menu-bar app running (informational)".to_string()
        } else {
            "Menu-bar app not running (informational)".to_string()
        },
        ok: true,
        fix: None,
        repair: None,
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
        repair: None,
    });
    out
}
