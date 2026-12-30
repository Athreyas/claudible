//! What each menu item does. Pure logic over `Paths` with injected side
//! effects (launchctl, child processes, installer, notifications) so tests
//! never touch the real system.
use crate::config::{Config, EngineKind, ReadMode, Speed};
use crate::doctor::Repair;
use crate::log::log;
use crate::login_item;
use crate::models::{self, ModelInstaller};
use crate::notify::Notifier;
use crate::paths::Paths;
use crate::{doctor, mute, speech, Result, SezitError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    ToggleMute,
    StopReading,
    RepeatLast,
    /// Use this voice, switching to its engine.
    SetVoice(EngineKind, String),
    SetSpeed(Speed),
    /// Download the Kokoro voices, then switch to them.
    DownloadKokoro,
    /// Install espeak-ng, or repair the one that is there.
    InstallEspeak,
    /// Open Homebrew's page: it installs espeak-ng.
    GetHomebrew,
    Upgrade,
    SetReadMode(ReadMode),
    ToggleCodeNotice,
    ToggleArchive,
    TestVoice,
    /// Play a sample of this voice without choosing it.
    PlayVoice(String),
    ToggleLoginItem,
    /// Change one setting, as `sezit config set` does.
    Set(&'static str, String),
    ResetShortcuts,
    /// Add or repair the hooks in Claude Code's settings.
    Connect,
    RunDoctor,
    /// Like `RunDoctor`, with the result in the settings window.
    CheckHealth,
    /// Put right what the health check found.
    Repair(Repair),
    CheckUpdates,
    /// Open the download page in the browser.
    OpenDownloads,
    /// Remove the hooks, the login item and the settings, and quit.
    Uninstall,
    Settings,
    About,
    Quit,
}

/// What an applied action did (tests assert it; the loop reacts to `Quit`).
#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    /// Mute flag now has this value.
    Muted(bool),
    Stopped,
    /// A child `sezit` process was started.
    Spawned,
    ConfigChanged,
    ArchiveToggled(bool),
    LoginItem(bool),
    Connected,
    Checked,
    DownloadFinished,
    /// The download failed; the failure was already notified.
    DownloadFailed,
    /// A notification with the result was shown.
    Notified,
    /// For the menu-bar loop to do: it owns the main thread.
    ShowAbout,
    ShowSettings,
    Quit,
}

/// Starts a child process and does not wait for it.
pub trait Spawner {
    fn spawn(&self, bin: &Path, args: &[&str]) -> Result<()>;

    /// Run a child to completion with its output appended to `log`.
    fn run_wait(&self, bin: &Path, args: &[&str], _log: &Path) -> Result<()> {
        self.spawn(bin, args)
    }
}

pub struct RealSpawner;

impl Spawner for RealSpawner {
    fn spawn(&self, bin: &Path, args: &[&str]) -> Result<()> {
        let mut child = Command::new(bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                SezitError::new(
                    format!("Can't start `sezit {}`", args.join(" ")),
                    format!("{}: {e}", bin.display()),
                    "Re-run `sezit setup` so the app knows where sezit is installed",
                )
            })?;
        // Reap it off-thread; the child speaks on its own.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    fn run_wait(&self, bin: &Path, args: &[&str], log: &Path) -> Result<()> {
        let open = || crate::log::open(log);
        let mut cmd = Command::new(bin);
        cmd.args(args).stdin(Stdio::null());
        // `upgrade` stops this app and must outlive it.
        crate::upgrade::own_session(&mut cmd);
        match (open(), open()) {
            (Ok(o), Ok(e)) => cmd.stdout(o).stderr(e),
            _ => cmd.stdout(Stdio::null()).stderr(Stdio::null()),
        };
        let what = format!("`sezit {}` failed", args.join(" "));
        let status = cmd.status().map_err(|e| {
            SezitError::new(
                what.clone(),
                e.to_string(),
                "Run it in a terminal to see why",
            )
        })?;
        if status.success() {
            Ok(())
        } else {
            Err(SezitError::new(
                what,
                format!("it exited with {status}; details are in {}", log.display()),
                format!("Run `sezit {}` in a terminal to see why", args.join(" ")),
            ))
        }
    }
}

pub struct ActionCtx<'a> {
    pub bin: PathBuf,
    pub spawner: &'a dyn Spawner,
    pub installer: &'a dyn ModelInstaller,
    pub notifier: &'a dyn Notifier,
}

/// The app's name, as people read it.
pub const TITLE: &str = "Sezit";

/// Serializes every load-modify-save of the config within this process.
static CONFIG_LOCK: Mutex<()> = Mutex::new(());

/// The one way menu actions change the config: holds the lock across the whole
/// load, modify and save so concurrent clicks never drop each other's change.
fn update_config(paths: &Paths, f: impl FnOnce(&mut Config) -> Result<()>) -> Result<Outcome> {
    let _guard = CONFIG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut cfg = Config::load(paths)?;
    f(&mut cfg)?;
    cfg.save(paths)?;
    Ok(Outcome::ConfigChanged)
}

static DOWNLOADING: AtomicBool = AtomicBool::new(false);

/// Progress of the menu bar's Kokoro download, shown in the menu itself
/// (notifications can be hidden by macOS).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum DownloadStatus {
    #[default]
    Idle,
    /// Percent done.
    Running(u8),
    /// Short reason; the full error went to the log.
    Failed(String),
}

static STATUS: Mutex<DownloadStatus> = Mutex::new(DownloadStatus::Idle);

/// A background job started from the menu (espeak-ng install, upgrade).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum JobStatus {
    #[default]
    Idle,
    Running,
    Failed(String),
}

/// What the settings window's health check found.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Health {
    #[default]
    Unknown,
    Checking,
    Good,
    /// The first problem and how to fix it, how many there are, and what can
    /// be done about the first from here.
    Bad(String, usize, Option<Repair>),
}

/// The last check for a newer version.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UpdateCheck {
    #[default]
    Never,
    Checking,
    Done,
    Failed,
}

static HEALTH: Mutex<Health> = Mutex::new(Health::Unknown);
static UPDATE_CHECK: Mutex<UpdateCheck> = Mutex::new(UpdateCheck::Never);

pub fn health() -> Health {
    get(&HEALTH)
}

pub fn update_check() -> UpdateCheck {
    get(&UPDATE_CHECK)
}

static ESPEAK_JOB: Mutex<JobStatus> = Mutex::new(JobStatus::Idle);
static UPGRADE_JOB: Mutex<JobStatus> = Mutex::new(JobStatus::Idle);
static UPDATE: Mutex<Option<String>> = Mutex::new(None);
static APP_DOWNLOAD: Mutex<bool> = Mutex::new(false);

fn get<T: Clone>(m: &Mutex<T>) -> T {
    m.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn put<T>(m: &Mutex<T>, v: T) {
    *m.lock().unwrap_or_else(|p| p.into_inner()) = v;
}

pub fn espeak_job() -> JobStatus {
    get(&ESPEAK_JOB)
}

pub fn upgrade_job() -> JobStatus {
    get(&UPGRADE_JOB)
}

/// The newer version the update check found, if any.
pub fn update_available() -> Option<String> {
    get(&UPDATE)
}

/// Whether that version has a Mac app to download. Only the app asks.
pub fn app_download() -> bool {
    get(&APP_DOWNLOAD)
}

/// Record the update check's result. Returns true if this version is new
/// to this process (so it is announced once).
pub fn set_update_available(v: Option<String>) -> bool {
    let mut cur = UPDATE.lock().unwrap_or_else(|p| p.into_inner());
    let fresh = v.is_some() && *cur != v;
    *cur = v;
    fresh
}

fn set_status(s: DownloadStatus) {
    *STATUS.lock().unwrap_or_else(|p| p.into_inner()) = s;
}

/// The download state of this process (always `Idle` outside the menu bar).
pub fn download_status() -> DownloadStatus {
    STATUS.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// What is on disk for each model file, for the log.
fn model_files_report(paths: &Paths) -> String {
    models::PINNED
        .iter()
        .map(|f| {
            let p = paths.models_dir.join(f.name);
            let part = paths.models_dir.join(format!("{}.part", f.name));
            let size = |p: &Path| std::fs::metadata(p).ok().map(|m| m.len());
            match (size(&p), size(&part)) {
                (Some(n), _) => format!("{}: {n} of {} bytes", p.display(), f.bytes),
                (None, Some(n)) => format!("{}: missing, {n} bytes partly downloaded", p.display()),
                (None, None) => format!("{}: missing", p.display()),
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Clears the in-progress flag when dropped, even if the download panics.
struct DownloadGuard;

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        // A download that ended without reporting (a panic) must not show
        // "Downloading..." forever.
        let mut st = STATUS.lock().unwrap_or_else(|p| p.into_inner());
        if matches!(*st, DownloadStatus::Running(_)) {
            *st = DownloadStatus::Failed("the download stopped unexpectedly".to_string());
        }
        drop(st);
        DOWNLOADING.store(false, Ordering::SeqCst);
    }
}

fn describe(e: &SezitError) -> String {
    format!("{}: {}. {}", e.what, e.why, e.fix)
}

/// Apply one menu action. Errors carry what/why/fix; use `run` to also
/// notify and log them.
pub fn apply(action: Action, paths: &Paths, ctx: &ActionCtx) -> Result<Outcome> {
    match action {
        Action::ToggleMute => {
            let now = !mute::is_muted(paths);
            mute::set_muted(paths, now)?;
            Ok(Outcome::Muted(now))
        }
        Action::StopReading => speech::stop(paths).map(|_| Outcome::Stopped),
        Action::RepeatLast => ctx
            .spawner
            .spawn(&ctx.bin, &["repeat"])
            .map(|_| Outcome::Spawned),
        Action::TestVoice => ctx
            .spawner
            .spawn(&ctx.bin, &["say-test"])
            .map(|_| Outcome::Spawned),
        Action::PlayVoice(name) => ctx
            .spawner
            .spawn(&ctx.bin, &["say-test", "--voice", &name])
            .map(|_| Outcome::Spawned),
        Action::SetVoice(engine, name) => update_config(paths, |c| {
            c.engine = engine;
            if engine == EngineKind::Kokoro {
                c.kokoro_voice = name;
            } else if name == super::voices::SYSTEM_DEFAULT {
                c.voice = None;
            } else {
                c.voice = Some(name);
            }
            Ok(())
        }),
        Action::SetSpeed(s) => update_config(paths, |c| {
            c.speed = s;
            Ok(())
        }),
        Action::SetReadMode(m) => update_config(paths, |c| {
            c.read_mode = m;
            Ok(())
        }),
        Action::ToggleCodeNotice => update_config(paths, |c| {
            c.code_notice = !c.code_notice;
            Ok(())
        }),
        Action::ToggleArchive => toggle_archive(paths, ctx),
        Action::ToggleLoginItem => {
            if login_item::is_enabled(&paths.launch_agents) {
                login_item::remove(&paths.launch_agents)?;
                Ok(Outcome::LoginItem(false))
            } else {
                login_item::add(&paths.launch_agents, &ctx.bin)?;
                Ok(Outcome::LoginItem(true))
            }
        }
        Action::DownloadKokoro => {
            let out = download_kokoro(paths, ctx);
            // Only once the voices are really there, so a failed download
            // leaves the current voice alone.
            if models::is_installed(paths) {
                update_config(paths, |c| {
                    c.engine = EngineKind::Kokoro;
                    Ok(())
                })?;
            }
            Ok(out)
        }
        Action::GetHomebrew => ctx
            .spawner
            .spawn(&crate::tools::system("/usr/bin/open"), &["https://brew.sh"])
            .map(|()| Outcome::Spawned),
        Action::InstallEspeak => {
            put(&ESPEAK_JOB, JobStatus::Running);
            ctx.notifier.notify(
                TITLE,
                "Installing espeak-ng with Homebrew. This takes a minute.",
            );
            match crate::helper::install(paths, ctx.installer, Some(&paths.log_file)) {
                Ok(()) => {
                    put(&ESPEAK_JOB, JobStatus::Idle);
                    put(&HEALTH, Health::Unknown);
                    ctx.notifier
                        .notify(TITLE, "espeak-ng is installed. Kokoro is ready.");
                    Ok(Outcome::Notified)
                }
                Err(e) => {
                    put(&ESPEAK_JOB, JobStatus::Failed(e.why.clone()));
                    Err(e)
                }
            }
        }
        Action::Upgrade => {
            put(&UPGRADE_JOB, JobStatus::Running);
            // `sezit upgrade` restarts this app on the new version when it
            // succeeds. If it returns, there was nothing newer or it failed.
            match ctx
                .spawner
                .run_wait(&ctx.bin, &["upgrade"], &paths.log_file)
            {
                Ok(()) => {
                    put(&UPGRADE_JOB, JobStatus::Idle);
                    set_update_available(None);
                    Ok(Outcome::Spawned)
                }
                Err(e) => {
                    put(&UPGRADE_JOB, JobStatus::Failed(e.why.clone()));
                    Err(e)
                }
            }
        }
        Action::Set(key, value) => update_config(paths, |c| c.set(key, &value, &paths.home)),
        Action::ResetShortcuts => update_config(paths, |c| {
            let new = Config::default();
            c.shortcut_stop = new.shortcut_stop;
            c.shortcut_repeat = new.shortcut_repeat;
            c.shortcut_mute = new.shortcut_mute;
            Ok(())
        }),
        Action::Connect => {
            let connected = doctor::connect(paths, &ctx.bin, &login_item::RealLaunchCtl);
            put(&HEALTH, Health::Unknown);
            connected.map(|()| Outcome::Connected)
        }
        Action::Repair(what) => {
            put(&HEALTH, Health::Checking);
            let done = match what {
                Repair::Hooks | Repair::OldName => apply(Action::Connect, paths, ctx),
                Repair::Settings => Config::repair(paths).map(|_| Outcome::ConfigChanged),
                Repair::Espeak => apply(Action::InstallEspeak, paths, ctx),
                Repair::Voices => apply(Action::DownloadKokoro, paths, ctx),
            };
            let checked = apply(Action::CheckHealth, paths, ctx);
            done.and(checked)
        }
        Action::CheckHealth => {
            put(&HEALTH, Health::Checking);
            let checks = doctor::doctor(paths);
            let mut failing = checks.iter().filter(|c| !c.ok);
            let found = match failing.next() {
                None => Health::Good,
                Some(first) => Health::Bad(
                    match &first.fix {
                        _ if first.repair == Some(Repair::Espeak) => {
                            "The natural voices need espeak-ng, which is missing or doesn't work. Fix has Homebrew install it.".into()
                        }
                        _ if first.repair.is_some() => format!(
                            "{}. {}",
                            first.name,
                            first.repair.map_or("", Repair::promise)
                        ),
                        Some(fix) => format!("{}: {fix}", first.name),
                        None => first.name.clone(),
                    },
                    1 + failing.count(),
                    first.repair,
                ),
            };
            put(&HEALTH, found);
            Ok(Outcome::Checked)
        }
        Action::CheckUpdates => {
            // The window shows the answer, so there is nothing to announce.
            check_for_update(paths, None);
            Ok(Outcome::Checked)
        }
        Action::OpenDownloads => ctx
            .spawner
            .spawn(
                &crate::tools::system("/usr/bin/open"),
                &[crate::upgrade::DOWNLOADS],
            )
            .map(|_| Outcome::Spawned),
        Action::Uninstall => ctx
            .spawner
            .run_wait(&ctx.bin, &["uninstall"], &paths.log_file)
            .map(|_| Outcome::Quit),
        Action::RunDoctor => {
            ctx.notifier.notify(TITLE, &doctor_summary(paths));
            Ok(Outcome::Notified)
        }
        Action::Settings => Ok(Outcome::ShowSettings),
        Action::About => Ok(Outcome::ShowAbout),
        Action::Quit => Ok(Outcome::Quit),
    }
}

/// Ask crates.io for a newer version, and tell `notifier` about one that is new
/// to this process. Returns false if crates.io could not be asked.
pub fn check_for_update(paths: &Paths, notifier: Option<&dyn Notifier>) -> bool {
    let Ok(current) = semver::Version::parse(env!("CARGO_PKG_VERSION")) else {
        return true;
    };
    put(&UPDATE_CHECK, UpdateCheck::Checking);
    match crate::upgrade::fetch_versions() {
        Ok((max, stable)) => {
            let newer = crate::upgrade::newer_version(&current, max.as_deref(), stable.as_deref());
            let app = crate::upgrade::this_install() == crate::upgrade::InstallKind::App;
            put(
                &APP_DOWNLOAD,
                app && newer.as_ref().is_some_and(crate::upgrade::has_download),
            );
            let newer = newer.map(|v| v.to_string());
            if set_update_available(newer.clone()) {
                if let Some(v) = newer {
                    log(paths, &format!("update available: {v}"));
                    if let Some(n) = notifier {
                        n.notify(
                            TITLE,
                            &format!("Sezit {v} is available. Open the menu to update."),
                        );
                    }
                }
            }
            put(&UPDATE_CHECK, UpdateCheck::Done);
            true
        }
        Err(e) => {
            // Tried again every few minutes: once in the log is enough.
            static LOGGED: Mutex<String> = Mutex::new(String::new());
            let line = format!("update check failed: {}: {}", e.what, e.why);
            let mut logged = LOGGED.lock().unwrap_or_else(|p| p.into_inner());
            if *logged != line {
                log(paths, &line);
                *logged = line;
            }
            put(&UPDATE_CHECK, UpdateCheck::Failed);
            false
        }
    }
}

/// `apply`, turning any error into a notification and a log line.
/// Returns `None` when the action failed.
pub fn run(action: Action, paths: &Paths, ctx: &ActionCtx) -> Option<Outcome> {
    match apply(action.clone(), paths, ctx) {
        Ok(o) => Some(o),
        Err(e) => {
            report_error(paths, ctx.notifier, &format!("{action:?}"), &e);
            None
        }
    }
}

fn report_error(paths: &Paths, notifier: &dyn Notifier, what_ran: &str, e: &SezitError) {
    let text = describe(e);
    log(paths, &format!("menu action {what_ran} failed: {text}"));
    notifier.notify(TITLE, &text);
}

fn toggle_archive(paths: &Paths, ctx: &ActionCtx) -> Result<Outcome> {
    let mut enabled_dir = None;
    update_config(paths, |cfg| {
        if cfg.archive_enabled {
            cfg.archive_enabled = false;
        } else {
            crate::fsutil::create_private_dir(&cfg.archive_dir)?;
            cfg.archive_enabled = true;
            enabled_dir = Some(cfg.archive_dir.clone());
        }
        Ok(())
    })?;
    let Some(dir) = enabled_dir else {
        return Ok(Outcome::ArchiveToggled(false));
    };
    ctx.notifier.notify(
        TITLE,
        &format!(
            "Saving transcripts to {}. They may contain code and secrets.",
            dir.display()
        ),
    );
    Ok(Outcome::ArchiveToggled(true))
}

fn begin_download() -> Option<DownloadGuard> {
    (!DOWNLOADING.swap(true, Ordering::SeqCst)).then_some(DownloadGuard)
}

fn download_kokoro(paths: &Paths, ctx: &ActionCtx) -> Outcome {
    log(
        paths,
        &format!(
            "Kokoro download requested; found {}",
            model_files_report(paths)
        ),
    );
    if models::is_installed(paths) {
        set_status(DownloadStatus::Idle);
        ctx.notifier
            .notify(TITLE, "The Kokoro voice is already downloaded.");
        return Outcome::DownloadFinished;
    }
    let Some(_guard) = begin_download() else {
        ctx.notifier
            .notify(TITLE, "The Kokoro voice is already downloading.");
        return Outcome::DownloadFinished;
    };
    ctx.notifier.notify(
        TITLE,
        "Downloading the Kokoro voice (about 350 MB). You can keep working.",
    );
    set_status(DownloadStatus::Running(0));
    let mut next = 25;
    let mut progress = |done: u64, total: u64| {
        let pct = (done * 100).checked_div(total).unwrap_or(100);
        set_status(DownloadStatus::Running(pct.min(99) as u8));
        if pct >= next && pct < 100 {
            ctx.notifier
                .notify(TITLE, &format!("Downloading the Kokoro voice: {pct}%"));
            next = (pct / 25 + 1) * 25;
        }
    };
    match ctx.installer.install(paths, &mut progress) {
        Ok(()) => {
            set_status(DownloadStatus::Idle);
            log(paths, "Kokoro download finished");
            ctx.notifier.notify(
                TITLE,
                if crate::deps::espeak_installed() {
                    "The natural voices are ready and in use. Change them under Voice in the menu."
                } else {
                    "The natural voices are ready, but need espeak-ng. Add it under Voice in the menu."
                },
            );
            Outcome::DownloadFinished
        }
        Err(e) => {
            set_status(DownloadStatus::Failed(e.why.clone()));
            report_error(paths, ctx.notifier, "DownloadKokoro", &e);
            Outcome::DownloadFailed
        }
    }
}

fn doctor_summary(paths: &Paths) -> String {
    let checks = doctor::doctor(paths);
    let failing: Vec<_> = checks.iter().filter(|c| !c.ok).collect();
    let Some(first) = failing.first() else {
        return "All checks passed.".to_string();
    };
    let n = failing.len();
    format!(
        "{n} problem{} \u{2014} run `sezit doctor` in a terminal. First: {}. Fix: {}",
        if n == 1 { "" } else { "s" },
        first.name,
        first.fix.as_deref().unwrap_or("see `sezit doctor`")
    )
}
