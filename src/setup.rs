use crate::config::{Config, EngineKind};
use crate::login_item::{self, LaunchCtl};
use crate::models::{self, ModelInstaller, RealInstaller};
use crate::paths::Paths;
use crate::prompt::Prompter;
use crate::{hooks, ClaudibleError, Result};
use std::path::{Path, PathBuf};

/// The `menubar` subcommand exists, so setup may offer the login item that runs it.
pub const MENUBAR_AVAILABLE: bool = true;

pub const ENGINE_OPTIONS: [&str; 2] = [
    "System voice (instant, no download)",
    "Kokoro voice (higher quality, one-time download of about 350 MB)",
];

/// claudible v0.1 supports Apple Silicon macOS only.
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

fn io_err(what: String, e: std::io::Error) -> ClaudibleError {
    ClaudibleError::new(what, e.to_string(), "Check the folder's permissions")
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
    p.info("Welcome to claudible: it makes Claude Code speak its replies.");
    if !is_supported_platform() {
        p.info(
            "Warning: claudible v0.1 targets Apple Silicon Macs. It may not work on this machine.",
        );
    }

    let mut cfg = Config::load(paths)?;
    let pick = p.choose(
        "Which voice do you want?",
        &ENGINE_OPTIONS,
        usize::from(cfg.engine == EngineKind::Kokoro),
    );
    if pick == 1 {
        cfg.engine = EngineKind::Kokoro;
        p.info("Kokoro selected. It also needs espeak-ng: `brew install espeak-ng`.");
        offer_download(p, paths, installer);
    } else {
        cfg.engine = EngineKind::Say;
    }

    let old_mute = paths.claude_dir.join(".mute");
    if old_mute.exists() && !paths.mute_flag.exists() {
        std::fs::create_dir_all(&paths.config_dir)
            .map_err(|e| io_err(format!("Can't create {}", paths.config_dir.display()), e))?;
        std::fs::copy(&old_mute, &paths.mute_flag)
            .map_err(|e| io_err("Can't migrate the old mute flag".to_string(), e))?;
        p.info("Kept your existing mute setting.");
    }

    let foreign = hooks::find_foreign_speakers(&paths.claude_settings)?;
    if !foreign.is_empty() {
        for h in &foreign {
            p.info(&format!(
                "Found another speaker ({}): {}",
                h.event, h.command
            ));
        }
        if p.confirm(
            "Remove the other speaker hooks so replies are not read twice?",
            true,
        ) {
            hooks::remove_hooks(&paths.claude_settings, &foreign)?;
            p.info("Removed (a backup of settings.json was kept).");
        } else {
            p.info("Kept the other speaker hooks: replies may be read twice. `claudible doctor` will flag this.");
        }
    }

    let report = hooks::install(&paths.claude_settings, bin)?;
    if report.added.is_empty() {
        p.info("Hooks were already installed.");
    } else {
        p.info(&format!(
            "Added hooks to {}: {}",
            paths.claude_settings.display(),
            report.added.join(", ")
        ));
    }

    if p.confirm(
        "Save a copy of each reply as a Markdown transcript? Transcripts may contain code and secrets.",
        false,
    ) {
        match crate::fsutil::create_private_dir(&cfg.archive_dir) {
            Ok(()) => cfg.archive_enabled = true,
            Err(e) => p.info(&format!(
                "Warning: could not set up transcript saving, so it stays off. {}: {}. Fix the folder or choose another with `claudible config set archive_dir /path`, then run `claudible config set archive_enabled true`. (On macOS, ~/Documents may need a privacy permission for your terminal app.)",
                e.what, e.why
            )),
        }
    }

    cfg.save(paths)?;

    let mut login = "skipped";
    if menubar && p.confirm("Start the menu-bar app at login?", true) {
        match login_item::enable(&paths.launch_agents, bin, ctl) {
            Ok(()) => login = "on",
            Err(e) => {
                login = "NOT enabled";
                p.info(&format!(
                    "Warning: could not enable the login item. {}: {}. {}",
                    e.what, e.why, e.fix
                ));
            }
        }
    }

    p.info(&format!(
        "Done. Hooks: installed. Engine: {}. Archive: {}. Login item: {login}. Run `claudible doctor` to check everything.",
        cfg.get("engine").unwrap_or_default(),
        if cfg.archive_enabled { "on" } else { "off" }
    ));
    p.info("Pick a voice: `claudible voices`. Shortcuts while the menu bar runs: stop \u{2303}\u{2325}S, repeat \u{2303}\u{2325}R, mute \u{2303}\u{2325}M (change with `claudible config`).");
    Ok(())
}

/// Offer the one-time Kokoro download. A failure is never fatal: the engine
/// stays Kokoro and speech falls back to `say` until the model is installed.
fn offer_download(p: &dyn Prompter, paths: &Paths, installer: &dyn ModelInstaller) {
    const RETRY: &str = "You can install it later with `claudible kokoro install`.";
    if models::is_installed(paths) {
        p.info("The Kokoro voice is already downloaded.");
        return;
    }
    if !p.confirm("Download the Kokoro voice now (about 350 MB)?", true) {
        p.info(&format!("Skipped the download. {RETRY}"));
        return;
    }
    let mut next_pct = 10;
    let mut progress = |done: u64, total: u64| {
        let pct = (done * 100).checked_div(total).unwrap_or(100);
        if pct >= next_pct {
            p.info(&format!("Downloading the Kokoro voice: {pct}%"));
            next_pct = (pct / 10 + 1) * 10;
        }
    };
    match installer.install(paths, &mut progress) {
        Ok(()) => p.info("The Kokoro voice is installed."),
        Err(e) => p.info(&format!(
            "Warning: the Kokoro download failed. {}: {}. {}. Setup continues and the system voice is used meanwhile. {RETRY}",
            e.what, e.why, e.fix
        )),
    }
}
