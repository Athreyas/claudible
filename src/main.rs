use clap::{Parser, Subcommand};
use claudible::config::{Config, EngineKind};
use claudible::engine::select_engine;
use claudible::menubar::voices::{self, SYSTEM_DEFAULT};
use claudible::menubar::Start;
use claudible::mute::{is_muted, set_muted};
use claudible::paths::Paths;
use claudible::speech::{run_hook, stop};

/// Makes Claude Code speak its replies.
#[derive(Parser)]
#[command(name = "claudible", version, about)]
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
        /// Try this voice without changing the config (see `claudible voices`).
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
    /// Remove hooks, login item and claudible's own files.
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

fn config_cmd(paths: &Paths, action: Option<ConfigCmd>) -> claudible::Result<()> {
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
                return Err(claudible::ClaudibleError::new(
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
                    return Err(claudible::ClaudibleError::new(
                        format!("There is no system voice called \"{v}\" on this Mac"),
                        "macOS does not list it",
                        "Run `claudible voices --engine say --all` to see the names",
                    ));
                }
            }
            cfg.save(paths)?;
        }
    }
    Ok(())
}

fn current_bin() -> claudible::Result<std::path::PathBuf> {
    let fail = |e: std::io::Error| {
        claudible::ClaudibleError::new(
            "Can't find the claudible program's own path",
            e.to_string(),
            "Run claudible by its full path",
        )
    };
    let exe = std::env::current_exe()
        .map_err(fail)?
        .canonicalize()
        .map_err(fail)?;
    Ok(claudible::setup::stable_bin_path(&exe))
}

fn upgrade_cmd(paths: &Paths, check: bool) -> claudible::Result<()> {
    use claudible::upgrade::{self, InstallKind, Restart};
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("own version is semver");
    println!("Installed: claudible {current}");
    let (max, stable) = upgrade::fetch_versions()?;
    let Some(newer) = upgrade::newer_version(&current, max.as_deref(), stable.as_deref()) else {
        println!("You have the latest version.");
        return Ok(());
    };
    println!("Available: claudible {newer}");
    let bin = current_bin()?;
    let cargo_home = upgrade::cargo_home();
    let kind = upgrade::install_kind(&bin, &cargo_home);
    let cmd = format!("cargo {}", upgrade::cargo_args(&newer).join(" "));
    if check {
        match kind {
            InstallKind::Homebrew => println!("Upgrade with: brew upgrade claudible"),
            InstallKind::App => println!("Download the new version and replace this app with it."),
            _ => println!("Upgrade with: claudible upgrade"),
        }
        return Ok(());
    }
    match kind {
        InstallKind::Homebrew => {
            return Err(claudible::ClaudibleError::new(
                "This copy can't upgrade itself",
                "it came from Homebrew",
                "Run: brew upgrade claudible",
            ))
        }
        InstallKind::App => {
            return Err(claudible::ClaudibleError::new(
                "The app can't upgrade itself yet",
                format!("{} is a downloaded app", bin.display()),
                "Download the new version and replace this app with it",
            ))
        }
        InstallKind::Other => {
            return Err(claudible::ClaudibleError::new(
                "This copy can't upgrade itself",
                format!("{} was not installed with cargo or Homebrew", bin.display()),
                format!("Install the new version with: {cmd}"),
            ))
        }
        InstallKind::Cargo(home) => {
            println!("Running: {cmd}   (this compiles claudible and takes a few minutes)");
            upgrade::cargo_install(&home, &newer)?;
        }
    }
    match upgrade::restart_menubar(paths, &bin) {
        Restart::NotRunning => {}
        Restart::Restarted => println!("Restarted the menu-bar app on the new version."),
        Restart::Failed => println!(
            "The menu-bar app is still the old one. Quit it from its menu, then run: claudible menubar"
        ),
    }
    println!("Upgraded to claudible {newer}. Hooks and settings are unchanged; run `claudible doctor` to check.");
    Ok(())
}

fn doctor_cmd(paths: &Paths) {
    let checks = claudible::doctor::doctor(paths);
    let mut failed = false;
    for c in &checks {
        println!("{} {}", if c.ok { "\u{2713}" } else { "\u{2717}" }, c.name);
        if let Some(fix) = &c.fix {
            println!("    Fix: {fix}");
            failed = true;
        }
    }
    if failed {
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
        claudible::log::log(paths, "setsid failed in detached speaker");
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
        claudible::log::log(paths, &format!("config error, using defaults: {e}"));
        Config::defaults_for(paths)
    })
}

/// Detach, then run `work` with the configured engine in the child. Returns
/// immediately in the parent. Every spoken path goes through here, so the
/// speaker always has its own session and a pid record that `stop` can find.
fn run_detached(paths: &Paths, cfg: &Config, work: impl FnOnce(&dyn claudible::engine::Engine)) {
    if !detach(paths) {
        return;
    }
    let engine = select_engine(cfg, paths);
    work(engine.as_ref());
}

/// Speak `text` in a detached child, interrupting any current reading first.
fn speak_detached(paths: &Paths, cfg: &Config, text: &str, what: &str) {
    run_detached(paths, cfg, |engine| {
        if let Err(e) = claudible::speech::speak_text(paths, engine, text) {
            claudible::log::log(paths, &format!("{what} failed: {e}"));
        }
    });
}

/// Speak the saved last reply in a detached child. Silent when there is none.
fn repeat(paths: &Paths) {
    let Some(text) = claudible::speech::last_reply(paths) else {
        return;
    };
    speak_detached(paths, &config_or_defaults(paths), &text, "repeat");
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
    speak_detached(paths, &cfg, "This is claudible speaking.", "say-test");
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
            println!("For a more natural voice, use Kokoro: `claudible voices --engine kokoro`.");
            println!("Better system voices (Premium/Enhanced): System Settings > Accessibility > Spoken Content > System voice > Manage Voices.");
            "voice"
        }
        EngineKind::Kokoro => {
            let installed = claudible::models::is_installed(paths);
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
                println!("Download it (about 350 MB, needs `brew install espeak-ng`): claudible kokoro install\n");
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
            "\nNote: the active engine is {}. Switch with `claudible config set engine {}`.",
            cfg.engine.as_str(),
            engine.as_str()
        );
    }
    println!("\nHear one:   claudible say-test --voice \"<name>\"");
    println!("Choose one: claudible config set {key} \"<name>\"");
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

fn kokoro_cmd(paths: &Paths, action: KokoroCmd) -> claudible::Result<()> {
    use claudible::models;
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
                println!("Install with: claudible kokoro install");
            }
            Ok(())
        }
        KokoroCmd::Install { from } => {
            if !claudible::deps::espeak_installed() {
                claudible::setup::offer_espeak(
                    &claudible::prompt::TtyPrompter,
                    &claudible::models::RealInstaller,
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
                        "Note: the config file could not be read ({}). Fix it, then run `claudible doctor`.",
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

fn report(r: claudible::Result<()>) {
    if let Err(e) = r {
        eprintln!("Error: {}\n  Why: {}\n  Fix: {}", e.what, e.why, e.fix);
        std::process::exit(1);
    }
}

/// `claudible` on its own: the help, and where to start if it isn't set up.
fn welcome(paths: &Paths) {
    use clap::CommandFactory;
    let _ = Cli::command().print_help();
    if !paths.config_file.exists() {
        println!("\nNew here? Run `claudible setup` to connect Claudible to Claude Code.");
    }
}

/// The Mac app was opened, by a double-click or from Spotlight.
fn open_app(paths: &Paths, app: &std::path::Path) -> claudible::Result<()> {
    if claudible::bundle::is_temporary(app) {
        claudible::menubar::ask_to_move();
        return Ok(());
    }
    // One from cargo may be running; this copy was asked for.
    claudible::upgrade::stop_menubar(paths);
    claudible::menubar::run(paths, &current_bin()?, Start::Opened)
}

fn main() {
    claudible::prompt::apply_color_preference();
    let cli = Cli::parse();
    let paths = Paths::from_env();
    match cli.command {
        None => match claudible::bundle::app_of(claudible::bundle::this_program()) {
            Some(app) => report(open_app(&paths, app)),
            None => welcome(&paths),
        },
        Some(Cmd::Speak) => speak(),
        Some(Cmd::Stop) => {
            if let Err(e) = stop(&paths) {
                claudible::log::log(&paths, &format!("stop failed: {e}"));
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
            if claudible::menubar::lock::is_held(&paths) {
                println!("The menu-bar app is already running.");
                return Ok(());
            }
            claudible::menubar::run(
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
            claudible::setup::run_setup(
                &claudible::prompt::TtyPrompter,
                &paths,
                &bin,
                &claudible::login_item::RealLaunchCtl,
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
                claudible::uninstall::run_uninstall(
                    &paths,
                    purge,
                    restore_backup,
                    &claudible::login_item::RealLaunchCtl,
                )
                .map(|()| {
                    println!("Removed claudible's hooks, login item, settings and logs. Saved transcripts are kept.");
                    println!("To remove the program too: cargo uninstall claudible");
                }),
            )
        }
        Some(Cmd::Kokoro { action }) => report(kokoro_cmd(&paths, action)),
        Some(Cmd::Config { action }) => report(config_cmd(&paths, action)),
        Some(Cmd::SayTest { voice }) => say_test(&paths, voice),
        Some(Cmd::Voices { engine, all }) => voices_cmd(&paths, engine, all),
    }
}
