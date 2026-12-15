use clap::{Parser, Subcommand};
use claudible::config::Config;
use claudible::engine::select_engine;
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
    SayTest,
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
    /// Download the Kokoro model (about 350 MB, the only network use).
    Install,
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

const CONFIG_KEYS: [&str; 9] = [
    "engine",
    "voice",
    "speed",
    "read_mode",
    "summary_sentences",
    "code_notice",
    "archive_enabled",
    "archive_dir",
    "kokoro_voice",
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

fn say_test(paths: &Paths) {
    speak_detached(
        paths,
        &config_or_defaults(paths),
        "This is claudible speaking.",
        "say-test",
    );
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
        KokoroCmd::Install => {
            if claudible::engine::kokoro::phonemize::find_espeak().is_none() {
                eprintln!("Note: Kokoro needs espeak-ng, which is not on your PATH. Install it with: brew install espeak-ng");
            }
            let mut next = 5;
            let files = models::ensure(paths, models::DEFAULT_BASE_URL, &mut |done, total| {
                let pct = (done * 100).checked_div(total).unwrap_or(100);
                if pct >= next {
                    eprintln!("Downloading the Kokoro voice: {pct}%");
                    next = (pct / 5 + 1) * 5;
                }
            })?;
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

fn main() {
    let cli = Cli::parse();
    let paths = Paths::from_env();
    match cli.command {
        None => {}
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
        Some(Cmd::Menubar { selftest }) => {
            report(current_bin().and_then(|bin| claudible::menubar::run(&paths, &bin, selftest)))
        }
        Some(Cmd::Setup) => report(current_bin().and_then(|bin| {
            claudible::setup::run_setup(
                &claudible::prompt::TtyPrompter,
                &paths,
                &bin,
                &claudible::login_item::RealLaunchCtl,
            )
        })),
        Some(Cmd::Doctor) => doctor_cmd(&paths),
        Some(Cmd::Uninstall {
            purge,
            restore_backup,
        }) => {
            if restore_backup {
                println!("Note: restoring the backup discards any settings.json changes made after install.");
            }
            report(claudible::uninstall::run_uninstall(
                &paths,
                purge,
                restore_backup,
                &claudible::login_item::RealLaunchCtl,
            ))
        }
        Some(Cmd::Kokoro { action }) => report(kokoro_cmd(&paths, action)),
        Some(Cmd::Config { action }) => report(config_cmd(&paths, action)),
        Some(Cmd::SayTest) => say_test(&paths),
    }
}
