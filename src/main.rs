use clap::{Parser, Subcommand};
use sezit::config::{Config, EngineKind};
use sezit::engine::select_engine;
use sezit::menubar::voices::{self, SYSTEM_DEFAULT};
use sezit::menubar::Start;
use sezit::mute::{is_muted, set_muted};
use sezit::paths::Paths;
use sezit::speech::{run_hook, stop};

/// Makes Claude Code speak its replies.
#[derive(Parser)]
#[command(name = "sezit", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Hook entry: read the hook JSON on stdin and speak the reply (detaches).
    Speak,
    /// Stop the reading in progress.
    Stop,
    /// Mute speech (also stops the current reading).
    Mute,
    /// Unmute speech.
    Unmute,
    /// Toggle mute.
    Toggle,
    /// Speak a short sample with the current config (in the background).
    SayTest {
        /// Try this voice without changing the config (see `sezit voices`).
        #[arg(long)]
        voice: Option<String>,
    },
    /// List the voices you can pick for the current engine.
    Voices {
        /// List the voices of this engine instead of the configured one.
        #[arg(long, value_parser = ["say", "kokoro"])]
        engine: Option<String>,
        /// Also list sound-effect voices and non-English Kokoro voices.
        #[arg(long)]
        all: bool,
    },
    /// Re-read the last reply aloud.
    #[command(hide = true)]
    Repeat,
    /// Run the menu-bar app.
    Menubar {
        /// Build the icon and menu, run about 2 seconds, then exit.
        #[arg(long, hide = true)]
        selftest: bool,
    },
    /// Guided first-time setup.
    Setup,
    /// Install the newest release over this one and restart the menu-bar app.
    Upgrade {
        /// Only say whether a newer version exists.
        #[arg(long)]
        check: bool,
    },
    /// Check that everything is installed and working.
    Doctor,
    /// Remove hooks, login item and sezit's own files.
    Uninstall {
        /// Also delete downloaded voice models.
        #[arg(long)]
        purge: bool,
        /// Restore the pre-install settings.json backup instead of removing hooks.
        #[arg(long)]
        restore_backup: bool,
    },
    /// Manage the Kokoro voice model.
    Kokoro {
        #[command(subcommand)]
        action: KokoroCmd,
    },
    /// Show or change settings.
    Config {
        #[command(subcommand)]
        action: Option<ConfigCmd>,
    },
}

#[derive(Subcommand)]
enum KokoroCmd {
    /// Download the Kokoro model (about 350 MB), or install files you already have.
    Install {
        /// Folder that already holds kokoro-v1.0.onnx and voices-v1.0.bin
        /// (checked against the pinned SHA-256, then copied).
        #[arg(long, value_name = "DIR")]
        from: Option<std::path::PathBuf>,
    },
    /// Show whether the model is installed.
    Status,
}

#[derive(Subcommand)]
enum ConfigCmd {
    /// Print one value.
    Get { key: String },
    /// Change one value.
    Set { key: String, value: String },
}

const CONFIG_KEYS: [&str; 13] = [
    "engine",
    "voice",
    "speed",
    "read_mode",
    "summary_sentences",
    "code_notice",
    "archive_enabled",
    "archive_dir",
    "kokoro_voice",
    "shortcut_stop",
    "shortcut_repeat",
    "shortcut_mute",
    "check_updates",
];

fn config_cmd(paths: &Paths, action: Option<ConfigCmd>) -> sezit::Result<()> {
    let mut cfg = Config::load(paths)?;
    match action {
        None => {
            for k in CONFIG_KEYS {
                println!("{k}={}", cfg.get(k).unwrap_or_default());
            }
        }
        Some(ConfigCmd::Get { key }) => match cfg.get(&key) {
            Some(v) => println!("{v}"),
            None => {
                return Err(sezit::SezitError::new(
                    format!("Unknown config key '{key}'"),
                    "there is no such setting",
                    format!("Use one of: {}", CONFIG_KEYS.join(", ")),
                ))
            }
        },
        Some(ConfigCmd::Set { key, value }) => {
            cfg.set(&key, &value, &paths.home)?;
            if let ("voice", Some(v)) = (key.as_str(), &cfg.voice) {
                if !voices::say_voice_exists(v) {
                    return Err(sezit::SezitError::new(
                        format!("There is no system voice called \"{v}\" on this Mac"),
                        "macOS does not list it",
                        "Run `sezit voices --engine say --all` to see the names",
                    ));
                }
            }
            cfg.save(paths)?;
            if key == "engine" || key == "kokoro_voice" {
                hint(&cfg, paths);
            }
        }
    }
    Ok(())
}

fn current_bin() -> sezit::Result<std::path::PathBuf> {
    let fail = |e: std::io::Error| {
        sezit::SezitError::new(
            "Can't find the sezit program's own path",
            e.to_string(),
            "Run sezit by its full path",
        )
    };
    let exe = std::env::current_exe()
        .map_err(fail)?
        .canonicalize()
        .map_err(fail)?;
    Ok(sezit::setup::stable_bin_path(&exe))
}

/// How the Mac app gets `newer`.
fn app_upgrade(newer: &semver::Version) -> String {
    use sezit::upgrade::{self, InstallKind, Renewal};
    match InstallKind::App.renewal(upgrade::has_download(newer)) {
        Renewal::ByHand(how) => how.to_string(),
        _ => format!("Download it from {}", upgrade::DOWNLOADS),
    }
}

fn upgrade_cmd(paths: &Paths, check: bool) -> sezit::Result<()> {
    use sezit::upgrade::{self, InstallKind, Restart};
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("own version is semver");
    println!("Installed: sezit {current}");
    let (max, stable) = upgrade::fetch_versions()?;
    let Some(newer) = upgrade::newer_version(&current, max.as_deref(), stable.as_deref()) else {
        println!("You have the latest version.");
        return Ok(());
    };
    println!("Available: sezit {newer}");
    let bin = current_bin()?;
    let cargo_home = upgrade::cargo_home();
    let kind = upgrade::install_kind(&bin, &cargo_home);
    let cmd = format!("cargo {}", upgrade::cargo_args(&newer).join(" "));
    if check {
        match kind {
            InstallKind::Homebrew => println!("Upgrade with: brew upgrade sezit"),
            InstallKind::App => println!("{}", app_upgrade(&newer)),
            _ => println!("Upgrade with: sezit upgrade"),
        }
        return Ok(());
    }
    match kind {
        InstallKind::Homebrew => {
            return Err(sezit::SezitError::new(
                "This copy can't upgrade itself",
                "it came from Homebrew",
                "Run: brew upgrade sezit",
            ))
        }
        InstallKind::App => {
            return Err(sezit::SezitError::new(
                "The app can't upgrade itself yet",
                format!("{} is part of a Mac app", bin.display()),
                app_upgrade(&newer),
            ))
        }
        InstallKind::Other => {
            return Err(sezit::SezitError::new(
                "This copy can't upgrade itself",
                format!("{} was not installed with cargo or Homebrew", bin.display()),
                format!("Install the new version with: {cmd}"),
            ))
        }
        InstallKind::Cargo(home) => {
            println!("Running: {cmd}   (this compiles sezit and takes a few minutes)");
            upgrade::cargo_install(&home, &newer)?;
        }
    }
    match upgrade::restart_menubar(paths, &bin) {
        Restart::NotRunning => {}
        Restart::Restarted => println!("Restarted the menu-bar app on the new version."),
        Restart::Failed => println!(
            "The menu-bar app is still the old one. Quit it from its menu, then run: sezit menubar"
        ),
    }
    println!(
        "Upgraded to sezit {newer}. Hooks and settings are unchanged; run `sezit doctor` to check."
    );
    if let Ok(cfg) = Config::load(paths) {
        hint(&cfg, paths);
    }
    Ok(())
}

fn doctor_cmd(paths: &Paths) {
    use sezit::doctor::{doctor, Check};
    use std::io::IsTerminal;
    fn show(checks: &[Check]) -> bool {
        for c in checks {
            println!("{} {}", if c.ok { "\u{2713}" } else { "\u{2717}" }, c.name);
            if let Some(fix) = &c.fix {
                println!("    Fix: {fix}");
            }
        }
        checks.iter().all(|c| c.fix.is_none())
    }
    let mut checks = doctor(paths);
    let mut good = show(&checks);
    let mut repairs: Vec<_> = checks.iter().filter_map(|c| c.repair).collect();
    repairs.dedup();
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        let mut done = false;
        for r in repairs {
            use sezit::prompt::Prompter;
            if !sezit::prompt::TtyPrompter.confirm(r.question(), true) {
                continue;
            }
            match current_bin().and_then(|bin| r.run(paths, &bin, &sezit::models::RealInstaller)) {
                Ok(()) => done = true,
                Err(e) => eprintln!("{e}"),
            }
        }
        if done {
            println!("\nChecking again:");
            checks = doctor(paths);
            good = show(&checks);
        }
    }
    if !good {
        std::process::exit(1);
    }
}

/// Fork into the background. Returns false in the parent (which should exit 0
/// at once) and true in the detached child, which has its own session and
/// no stdio, so Claude Code's hook runner sees EOF immediately.
fn detach(paths: &Paths) -> bool {
    // SAFETY: single-threaded at this point; fork then setsid in the child.
    let pid = unsafe { libc::fork() };
    if pid != 0 {
        return false; // parent (or fork failure): exit 0 immediately
    }
    if unsafe { libc::setsid() } < 0 {
        sezit::log::log(paths, "setsid failed in detached speaker");
    }
    // Release Claude Code's pipes so the hook runner sees EOF immediately.
    unsafe {
        let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
        if null >= 0 {
            for fd in 0..=2 {
                libc::dup2(null, fd);
            }
            if null > 2 {
                libc::close(null);
            }
        }
    }
    true
}

/// Config for a run that must not fail: on a bad file, log and use defaults.
fn config_or_defaults(paths: &Paths) -> Config {
    Config::load(paths).unwrap_or_else(|e| {
        sezit::log::log(paths, &format!("config error, using defaults: {e}"));
        Config::defaults_for(paths)
    })
}

/// Detach, then run `work` with the configured engine in the child. Returns
/// immediately in the parent. Every spoken path goes through here, so the
/// speaker always has its own session and a pid record that `stop` can find.
fn run_detached(paths: &Paths, cfg: &Config, work: impl FnOnce(&dyn sezit::engine::Engine)) {
    if !detach(paths) {
        return;
    }
    let engine = select_engine(cfg, paths);
    work(engine.as_ref());
}

/// Speak `text` in a detached child, interrupting any current reading first.
fn speak_detached(paths: &Paths, cfg: &Config, text: &str, what: &str) {
    run_detached(paths, cfg, |engine| {
        if let Err(e) = sezit::speech::speak_text(paths, engine, text) {
            sezit::log::log(paths, &format!("{what} failed: {e}"));
        }
    });
}

/// Speak the saved last reply in a detached child. Silent when there is none.
fn repeat(paths: &Paths) {
    let Some(text) = sezit::speech::last_reply(paths) else {
        return;
    };
    speak_detached(paths, &config_or_defaults(paths), &text, "repeat");
}

/// Say what the chosen voice still needs, so that a plain voice is no surprise.
fn hint(cfg: &Config, paths: &Paths) {
    if let Some(needs) = sezit::deps::natural_voice_needs(cfg, paths) {
        eprintln!("{needs}");
    }
}

fn say_test(paths: &Paths, voice: Option<String>) {
    let mut cfg = config_or_defaults(paths);
    if let Some(v) = voice {
        // The name says which engine it belongs to, whichever is active.
        cfg.engine = if voices::is_kokoro_name(&v) {
            EngineKind::Kokoro
        } else {
            EngineKind::Say
        };
        match cfg.engine {
            EngineKind::Say => cfg.voice = (v != "none" && v != SYSTEM_DEFAULT).then_some(v),
            EngineKind::Kokoro => cfg.kokoro_voice = v,
        }
    }
    hint(&cfg, paths);
    // Spelled the way the name is said: voices make other things of "Sezit".
    speak_detached(paths, &cfg, "This is says it, speaking.", "say-test");
}

fn voices_cmd(paths: &Paths, engine: Option<String>, all: bool) {
    let cfg = config_or_defaults(paths);
    let engine = match engine.as_deref() {
        Some("kokoro") => EngineKind::Kokoro,
        Some(_) => EngineKind::Say,
        None => cfg.engine,
    };
    let key = match engine {
        EngineKind::Say => {
            let current = cfg
                .voice
                .clone()
                .unwrap_or_else(|| SYSTEM_DEFAULT.to_string());
            let mut list = vec![SYSTEM_DEFAULT.to_string()];
            list.extend(voices::say_voices(all));
            println!("System voices (* = current):");
            for v in &list {
                println!("  {} {v}", if *v == current { "*" } else { " " });
            }
            if !all {
                println!("\nSound-effect voices are hidden; add --all to see them.");
            }
            println!("For a more natural voice, use Kokoro: `sezit voices --engine kokoro`.");
            println!("Better system voices (Premium/Enhanced): System Settings > Accessibility > Spoken Content > System voice > Manage Voices.");
            "voice"
        }
        EngineKind::Kokoro if !sezit::deps::espeak_installed() => {
            println!("The natural voices need espeak-ng, which is missing or doesn't work.");
            println!("Add it, and the voices if they aren't here yet, with: sezit kokoro install");
            return;
        }
        EngineKind::Kokoro => {
            let installed = sezit::models::is_installed(paths);
            let list = if installed {
                voices::kokoro_voices(paths, all)
            } else {
                voices::KOKORO_ENGLISH
                    .iter()
                    .map(|v| v.to_string())
                    .collect()
            };
            let (rec, rest) = voices::kokoro_split(&list);
            let row = |v: &String| {
                let mark = if *v == cfg.kokoro_voice { "*" } else { " " };
                println!("  {mark} {v:<12} {}", voices::kokoro_label(v));
            };
            if !installed {
                println!(
                    "The Kokoro voice isn't downloaded yet, so the system voice is used meanwhile."
                );
                println!("Download it (about 350 MB): sezit kokoro install\n");
            }
            println!("Kokoro voices, most natural first (* = current):");
            rec.iter().for_each(row);
            if !rest.is_empty() {
                println!("  More:");
                rest.iter().for_each(row);
            }
            if installed && !all {
                println!("\nOther-language voices are hidden; add --all to see them.");
            }
            "kokoro_voice"
        }
    };
    if engine != cfg.engine {
        println!(
            "\nNote: the active engine is {}. Switch with `sezit config set engine {}`.",
            cfg.engine.as_str(),
            engine.as_str()
        );
    }
    println!("\nHear one:   sezit say-test --voice \"<name>\"");
    println!("Choose one: sezit config set {key} \"<name>\"");
}

fn speak() {
    let paths = Paths::from_env();
    // Read stdin first so Claude Code's pipe is fully consumed before we detach.
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let cfg = config_or_defaults(&paths);
    run_detached(&paths, &cfg, |engine| {
        run_hook(input.as_bytes(), &paths, &cfg, engine);
    });
}

fn kokoro_cmd(paths: &Paths, action: KokoroCmd) -> sezit::Result<()> {
    use sezit::models;
    match action {
        KokoroCmd::Status => {
            let installed = models::is_installed(paths);
            println!(
                "Kokoro model: {}",
                if installed {
                    "installed"
                } else {
                    "not installed"
                }
            );
            for f in &models::PINNED {
                let size = std::fs::metadata(paths.models_dir.join(f.name)).map(|m| m.len());
                match size {
                    Ok(n) => println!("  {}: {n} of {} bytes", f.name, f.bytes),
                    Err(_) => println!("  {}: missing ({} bytes expected)", f.name, f.bytes),
                }
            }
            println!("Models folder: {}", paths.models_dir.display());
            if !installed {
                println!("Install with: sezit kokoro install");
            }
            Ok(())
        }
        KokoroCmd::Install { from } => {
            if !sezit::deps::espeak_installed() {
                sezit::setup::offer_espeak(
                    &sezit::prompt::TtyPrompter,
                    paths,
                    &sezit::models::RealInstaller,
                );
            }
            let files = if let Some(dir) = from {
                println!("Checking the files in {} ...", dir.display());
                models::import_from(paths, &dir, &models::PINNED)?
            } else {
                models::remove_damaged(paths, &models::PINNED)?;
                let mut next = 5;
                models::ensure(paths, models::DEFAULT_BASE_URL, &mut |done, total| {
                    let pct = (done * 100).checked_div(total).unwrap_or(100);
                    if pct >= next {
                        eprintln!("Downloading the Kokoro voice: {pct}%");
                        next = (pct / 5 + 1) * 5;
                    }
                })?
            };
            println!("Kokoro model: {}", files.model.display());
            println!("Kokoro voices: {}", files.voices.display());
            let engine = match Config::load(paths) {
                Ok(cfg) => cfg.engine,
                Err(e) => {
                    // The download succeeded; a broken config must not fail it.
                    eprintln!(
                        "Note: the config file could not be read ({}). Fix it, then run `sezit doctor`.",
                        e.why
                    );
                    Config::defaults_for(paths).engine
                }
            };
            if let Some(hint) = models::switch_hint(engine) {
                println!("{hint}");
            }
            Ok(())
        }
    }
}

fn report(r: sezit::Result<()>) {
    if let Err(e) = r {
        eprintln!("Error: {}\n  Why: {}\n  Fix: {}", e.what, e.why, e.fix);
        std::process::exit(1);
    }
}

/// `sezit` on its own: the help, and where to start if it isn't set up.
fn welcome(paths: &Paths) {
    use clap::CommandFactory;
    let _ = Cli::command().print_help();
    if !paths.config_file.exists() {
        println!("\nNew here? Run `sezit setup` to connect Sezit to Claude Code.");
    }
}

/// The Mac app was opened, by a double-click or from Spotlight.
fn open_app(paths: &Paths, app: &std::path::Path) -> sezit::Result<()> {
    if sezit::bundle::is_temporary(app) {
        sezit::menubar::ask_to_move();
        return Ok(());
    }
    // One from cargo may be running; this copy was asked for.
    sezit::upgrade::stop_menubar(paths);
    sezit::menubar::run(paths, &current_bin()?, Start::Opened)
}

fn main() {
    sezit::prompt::apply_color_preference();
    let cli = Cli::parse();
    if matches!(cli.command, None | Some(Cmd::Menubar { .. })) {
        sezit::bundle::adopt_claude_dir();
    }
    let paths = Paths::from_env();
    match cli.command {
        None => match sezit::bundle::app_of(sezit::bundle::this_program()) {
            Some(app) => report(open_app(&paths, app)),
            None => welcome(&paths),
        },
        Some(Cmd::Speak) => speak(),
        Some(Cmd::Stop) => {
            if let Err(e) = stop(&paths) {
                sezit::log::log(&paths, &format!("stop failed: {e}"));
            }
        }
        Some(Cmd::Mute) => report(set_muted(&paths, true)),
        Some(Cmd::Unmute) => report(set_muted(&paths, false)),
        Some(Cmd::Toggle) => {
            let now = !is_muted(&paths);
            report(set_muted(&paths, now));
            println!("{}", if now { "muted" } else { "unmuted" });
        }
        Some(Cmd::Repeat) => repeat(&paths),
        Some(Cmd::Menubar { selftest }) => report(current_bin().and_then(|bin| {
            if sezit::menubar::lock::is_held(&paths) {
                println!("The menu-bar app is already running.");
                return Ok(());
            }
            sezit::menubar::run(
                &paths,
                &bin,
                if selftest {
                    Start::Selftest
                } else {
                    Start::Quiet
                },
            )
        })),
        Some(Cmd::Setup) => report(current_bin().and_then(|bin| {
            sezit::setup::run_setup(
                &sezit::prompt::TtyPrompter,
                &paths,
                &bin,
                &sezit::login_item::RealLaunchCtl,
            )
        })),
        Some(Cmd::Upgrade { check }) => report(upgrade_cmd(&paths, check)),
        Some(Cmd::Doctor) => doctor_cmd(&paths),
        Some(Cmd::Uninstall {
            purge,
            restore_backup,
        }) => {
            if restore_backup {
                println!("Note: restoring the backup discards any settings.json changes made after install.");
            }
            report(
                sezit::uninstall::run_uninstall(
                    &paths,
                    purge,
                    restore_backup,
                    &sezit::login_item::RealLaunchCtl,
                )
                .map(|()| {
                    println!("Removed sezit's hooks, login item, settings and logs. Saved transcripts are kept.");
                    println!("To remove the program too: cargo uninstall sezit");
                }),
            )
        }
        Some(Cmd::Kokoro { action }) => report(kokoro_cmd(&paths, action)),
        Some(Cmd::Config { action }) => report(config_cmd(&paths, action)),
        Some(Cmd::SayTest { voice }) => say_test(&paths, voice),
        Some(Cmd::Voices { engine, all }) => voices_cmd(&paths, engine, all),
    }
}
