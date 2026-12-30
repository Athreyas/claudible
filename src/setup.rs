use crate::config::{Config, EngineKind};
use crate::login_item::{self, LaunchCtl};
use crate::models::{self, ModelInstaller, RealInstaller};
use crate::paths::Paths;
use crate::prompt::Prompter;
use crate::{hooks, Result, SezitError};
use std::path::{Path, PathBuf};

/// The `menubar` subcommand exists, so setup may offer the login item that runs it.
pub const MENUBAR_AVAILABLE: bool = true;

pub const ENGINE_OPTIONS: [&str; 2] = [
    "System voice (instant, no download)",
    "Kokoro voice (higher quality, one-time download of about 350 MB)",
];

/// sezit v0.1 supports Apple Silicon macOS only.
pub fn is_supported_platform() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// Prefer a stable `<prefix>/bin/<exe>` symlink over a versioned Cellar path,
/// so hooks survive `brew upgrade`.
pub fn stable_bin_path(exe: &Path) -> PathBuf {
    let real = exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf());
    let Some(name) = exe.file_name() else {
        return real;
    };
    // <prefix>/Cellar/<name>/<ver>/bin/<exe>
    let mut up = exe.ancestors().skip(4);
    let (Some(cellar), Some(prefix)) = (up.next(), up.next()) else {
        return real;
    };
    if cellar.file_name().is_none_or(|n| n != "Cellar") {
        return real;
    }
    let candidate = prefix.join("bin").join(name);
    match candidate.canonicalize() {
        Ok(c) if c == real => candidate,
        _ => real,
    }
}

fn io_err(what: String, e: std::io::Error) -> SezitError {
    SezitError::new(what, e.to_string(), "Check the folder's permissions")
}

pub fn run_setup(p: &dyn Prompter, paths: &Paths, bin: &Path, ctl: &dyn LaunchCtl) -> Result<()> {
    run_setup_with(p, paths, bin, ctl, MENUBAR_AVAILABLE, &RealInstaller)
}

/// `run_setup` with the menu-bar availability explicit (for tests).
pub fn run_setup_with(
    p: &dyn Prompter,
    paths: &Paths,
    bin: &Path,
    ctl: &dyn LaunchCtl,
    menubar: bool,
    installer: &dyn ModelInstaller,
) -> Result<()> {
    const STEPS: usize = 4;
    p.banner();
    if !is_supported_platform() {
        p.warn("sezit v0.1 targets Apple Silicon Macs. It may not work on this machine.");
    }

    // Fail now, not after a long download, if the settings can't be edited.
    hooks::find_foreign_speakers(&paths.claude_settings)?;
    let moved = crate::migrate::run(paths, bin, ctl);
    if let Some(m) = &moved {
        p.ok(match (m.settings, m.voices) {
            (true, true) => "Moved your settings and voices over from Claudible, Sezit's old name",
            (true, false) => "Moved your settings over from Claudible, Sezit's old name",
            (false, true) => "Moved your voices over from Claudible, Sezit's old name",
            (false, false) => "Took over from Claudible, Sezit's old name",
        });
        for e in &m.problems {
            p.warn(&format!("{}: {}. {}", e.what, e.why, e.fix));
        }
    }
    let first_run = !paths.config_file.exists();
    for what in Config::repair(paths)? {
        p.warn(&format!("Reset a setting that couldn't be used: {what}"));
    }

    p.step(1, STEPS, "Voice");
    let mut cfg = Config::load(paths)?;
    let pick = p.choose(
        "Which voice do you want?",
        &ENGINE_OPTIONS,
        usize::from(cfg.engine == EngineKind::Kokoro),
    );
    if pick == 1 {
        cfg.engine = EngineKind::Kokoro;
        offer_espeak(p, paths, installer);
        offer_download(p, paths, installer);
    } else {
        cfg.engine = EngineKind::Say;
    }

    let old_mute = paths.claude_dir.join(".mute");
    if first_run && old_mute.exists() && !paths.mute_flag.exists() {
        std::fs::create_dir_all(&paths.config_dir)
            .map_err(|e| io_err(format!("Can't create {}", paths.config_dir.display()), e))?;
        std::fs::copy(&old_mute, &paths.mute_flag)
            .map_err(|e| io_err("Can't migrate the old mute flag".to_string(), e))?;
        p.ok("Kept your existing mute setting");
    }

    p.step(2, STEPS, "Claude Code hooks");
    let foreign = hooks::find_foreign_speakers(&paths.claude_settings)?;
    if !foreign.is_empty() {
        for h in &foreign {
            p.warn(&format!(
                "Found another speaker ({}): {}",
                h.event, h.command
            ));
        }
        if p.confirm(
            "Remove the other speaker hooks so replies are not read twice?",
            true,
        ) {
            hooks::remove_hooks(&paths.claude_settings, &foreign)?;
            p.ok("Removed the other speaker hooks (a backup of settings.json was kept)");
        } else {
            p.warn("Kept the other speaker hooks: replies may be read twice. `sezit doctor` will flag this.");
        }
    }

    let other = hooks::our_programs(&paths.claude_settings)
        .into_iter()
        .find(|p| p != bin);
    let report = hooks::install(&paths.claude_settings, bin)?;
    if report.took_over || !report.added.is_empty() {
        crate::heard::forget(paths);
    }
    if report.took_over {
        p.ok("Claude Code now runs Sezit instead of Claudible");
    } else if let Some(other) = other {
        crate::heard::forget(paths);
        p.ok(&format!(
            "Claude Code now runs this copy instead of {}",
            other.display()
        ));
    } else if report.added.is_empty() {
        p.ok("Hooks already installed");
    } else {
        p.ok(&format!(
            "Added hooks to {}: {}",
            paths.claude_settings.display(),
            report.added.join(", ")
        ));
    }

    p.step(3, STEPS, "Transcripts");
    let archive = p.answer(
        "Save a Markdown transcript of each conversation? Transcripts may contain code and secrets.",
        cfg.archive_enabled,
    );
    if archive == Some(false) {
        cfg.archive_enabled = false;
    } else if archive == Some(true) {
        match crate::fsutil::create_private_dir(&cfg.archive_dir) {
            Ok(()) => {
                cfg.archive_enabled = true;
                p.ok(&format!("Transcripts go to {}", cfg.archive_dir.display()));
            }
            Err(e) => p.warn(&format!(
                "could not set up transcript saving, so it stays off. {}: {}. Fix the folder or choose another with `sezit config set archive_dir /path`, then run `sezit config set archive_enabled true`. (On macOS, ~/Documents may need a privacy permission for your terminal app.)",
                e.what, e.why
            )),
        }
    }

    cfg.save(paths)?;

    p.step(4, STEPS, "Menu bar");
    let mut login = None;
    let was_on = login_item::is_enabled(&paths.launch_agents);
    let answer = if menubar {
        p.answer("Start the menu-bar app at login?", first_run || was_on)
    } else {
        None
    };
    let keep_on = answer.is_none() && moved.as_ref().is_some_and(|m| m.login_item);
    if answer == Some(true) || keep_on {
        // An older copy still running would keep the new one from starting.
        crate::upgrade::stop_menubar(paths);
        match login_item::enable(&paths.launch_agents, bin, ctl) {
            Ok(()) => {
                p.ok("The menu-bar app starts at login (and is starting now)");
            }
            Err(e) => {
                login = Some("NOT enabled");
                p.warn(&format!(
                    "could not enable the login item. {}: {}. {}",
                    e.what, e.why, e.fix
                ));
            }
        }
    } else {
        if answer == Some(false) && was_on {
            login_item::remove(&paths.launch_agents)?;
            p.ok("The menu-bar app no longer starts at login");
        }
        if crate::upgrade::restart_menubar(paths, bin) == crate::upgrade::Restart::Restarted {
            p.ok("Restarted the menu-bar app");
        } else if moved.as_ref().is_some_and(|m| m.app_was_running)
            && crate::upgrade::start_menubar(paths, bin)
        {
            p.ok("Started the menu-bar app");
        }
    }
    let login = login.unwrap_or(if login_item::is_enabled(&paths.launch_agents) {
        "on"
    } else {
        "off"
    });

    let engine = match cfg.engine {
        EngineKind::Say => match &cfg.voice {
            Some(v) => format!("System voice ({v})"),
            None => "System voice".to_string(),
        },
        EngineKind::Kokoro if models::is_installed(paths) => format!(
            "Kokoro ({})",
            crate::menubar::voices::kokoro_label(&cfg.kokoro_voice)
        ),
        EngineKind::Kokoro => "Kokoro, not downloaded yet (system voice meanwhile)".to_string(),
    };
    let archive = if cfg.archive_enabled {
        format!("on, {}", cfg.archive_dir.display())
    } else {
        "off".to_string()
    };
    p.summary(
        &[
            ("Engine", engine),
            ("Hooks", "installed".to_string()),
            ("Transcripts", archive),
            ("Login item", login.to_string()),
            (
                "Shortcuts",
                "\u{2303}\u{2325}S stop  \u{2303}\u{2325}R repeat  \u{2303}\u{2325}M mute"
                    .to_string(),
            ),
        ],
        &[
            ("sezit say-test", "hear it now"),
            ("sezit voices", "pick a voice"),
            ("sezit doctor", "check everything"),
        ],
    );
    if moved.is_some() {
        p.info("Claudible itself is still installed. Once open Claude Code sessions are restarted, remove it with: cargo uninstall claudible");
    }
    Ok(())
}

/// Make sure there is an espeak-ng (Kokoro's phonemizer) that works, offering
/// to have Homebrew install or repair it. Never fatal: without it the system
/// voice is used.
pub fn offer_espeak(p: &dyn Prompter, paths: &Paths, installer: &dyn ModelInstaller) {
    use crate::engine::kokoro::phonemize::{espeak, Espeak};
    const UNTIL: &str = "Until then the system voice is used.";
    let (problem, offer) = match espeak() {
        Espeak::Ready(bin) => {
            p.ok(&format!(
                "espeak-ng is installed and works ({})",
                bin.display()
            ));
            return;
        }
        Espeak::Missing => ("Kokoro needs espeak-ng.".to_string(), "Install it"),
        Espeak::Broken(bin, why) => (
            format!(
                "Kokoro needs espeak-ng, and {} doesn't work: {why}.",
                bin.display()
            ),
            "Repair it",
        ),
    };
    let command = crate::deps::espeak_command();
    if crate::deps::find_brew().is_none() {
        p.warn(&format!("{problem} Homebrew installs it, and Homebrew is not on this Mac. Get it from https://brew.sh, then run `{command}`. {UNTIL}"));
        return;
    }
    p.warn(&problem);
    if !p.confirm(&format!("{offer} with Homebrew now ({command})?"), true) {
        p.warn(&format!(
            "Skipped espeak-ng. Do it later with `{command}`. {UNTIL}"
        ));
        return;
    }
    p.info(&format!("Running {command} ..."));
    match crate::helper::install(paths, installer, None) {
        Ok(()) => p.ok("espeak-ng is installed and works"),
        Err(e) => p.warn(&format!("{}: {}. {}. {UNTIL}", e.what, e.why, e.fix)),
    }
}

/// Offer the one-time Kokoro download. A failure is never fatal: the engine
/// stays Kokoro and speech falls back to `say` until the model is installed.
fn offer_download(p: &dyn Prompter, paths: &Paths, installer: &dyn ModelInstaller) {
    const RETRY: &str = "You can install it later with `sezit kokoro install`.";
    if models::is_installed(paths) {
        p.ok("The Kokoro voice is already downloaded");
        return;
    }
    if !p.confirm("Download the Kokoro voice now (about 350 MB)?", true) {
        p.warn(&format!("Skipped the download. {RETRY}"));
        return;
    }
    let mut last = None;
    let mut progress = |done: u64, total: u64| {
        let pct = (done * 100).checked_div(total).unwrap_or(100).min(100);
        if last != Some(pct) {
            last = Some(pct);
            p.progress("Downloading the Kokoro voice", pct);
        }
    };
    let result = installer.install(paths, &mut progress);
    if last.is_some_and(|l| l < 100) {
        // End the unfinished progress line before the next message.
        p.info("");
    }
    match result {
        Ok(()) => p.ok("The Kokoro voice is installed"),
        Err(e) => p.warn(&format!(
            "the Kokoro download failed. {}: {}. {}. Setup continues and the system voice is used meanwhile. {RETRY}",
            e.what, e.why, e.fix
        )),
    }
}
