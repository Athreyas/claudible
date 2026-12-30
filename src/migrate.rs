//! Moving in from Claudible, which is what this app was called up to
//! 0.1.0-rc.4. `setup` runs this first. Everything is moved rather than
//! copied, so running it again finds nothing to do. Saved transcripts stay
//! where they are, and `hooks::install` takes over the two hooks.

use crate::config::Config;
use crate::login_item::{self, LaunchCtl};
use crate::menubar::lock;
use crate::paths::Paths;
use crate::{fsutil, hooks, speech, upgrade, Result, SezitError};
use std::path::Path;

/// The old program, folder and hook name.
pub const OLD_NAME: &str = "claudible";
const OLD_LABEL: &str = "com.claudible.menubar";

/// What `run` found and did.
#[derive(Debug, Default)]
pub struct Moved {
    pub settings: bool,
    pub voices: bool,
    /// The old menu-bar app was running, or was set to start at login.
    pub app_was_running: bool,
    pub login_item: bool,
    /// What could not be moved. None of it stops setup.
    pub problems: Vec<SezitError>,
}

/// True if Claudible left anything here that `run` would take over.
pub fn is_needed(paths: &Paths) -> bool {
    let old = paths.of_claudible();
    old.config_dir.exists()
        || old.state_dir.exists()
        || old.models_dir.exists()
        || login_item::plist_path(&paths.launch_agents, OLD_LABEL).exists()
        || hooks::has_old_hooks(&paths.claude_settings)
}

/// Move `from` to `to` unless `from` is missing or `to` is already there.
fn move_to(from: &Path, to: &Path) -> Result<bool> {
    if to.exists() || std::fs::symlink_metadata(from).is_err() {
        return Ok(false);
    }
    if let Some(dir) = to.parent() {
        fsutil::create_private_dir(dir)?;
    }
    std::fs::rename(from, to).map_err(|e| {
        SezitError::new(
            format!("Can't move {}", from.display()),
            e.to_string(),
            format!("Move it by hand to {}", to.display()),
        )
    })?;
    Ok(true)
}

/// Stop Claudible and take over its settings, voices and login item.
/// `None` when there is nothing of Claudible's here.
pub fn run(paths: &Paths, bin: &Path, ctl: &dyn LaunchCtl) -> Option<Moved> {
    if !is_needed(paths) {
        return None;
    }
    let old = paths.of_claudible();
    let mut m = Moved::default();

    let _ = speech::stop(&old);
    m.app_was_running = lock::is_held(&old);
    let stopped = upgrade::stop_menubar(&old);
    if !stopped {
        m.problems.push(SezitError::new(
            "The Claudible menu-bar app is still running",
            "it did not quit",
            "Quit it from its menu",
        ));
    }
    match login_item::remove_label(&paths.launch_agents, OLD_LABEL) {
        Ok(true) => {
            m.login_item = true;
            let _ = ctl.bootout(OLD_LABEL);
            // Only written here; setup starts it once its settings are in place.
            if let Err(e) = login_item::add(&paths.launch_agents, bin) {
                m.problems.push(e);
            }
        }
        Ok(false) => {}
        Err(e) => m.problems.push(e),
    }

    let mut step = |from: &Path, to: &Path| match move_to(from, to) {
        Ok(done) => done,
        Err(e) => {
            m.problems.push(e);
            false
        }
    };
    // The settings copy to go back to is the one from before Claudible.
    if hooks::has_old_hooks(&paths.claude_settings) {
        step(
            &hooks::backup_path(&paths.claude_settings, OLD_NAME),
            &hooks::backup_path(&paths.claude_settings, hooks::NAME),
        );
    }
    let settings = step(&old.config_file, &paths.config_file);
    step(&old.mute_flag, &paths.mute_flag);
    step(&old.last_reply, &paths.last_reply);
    step(&old.log_file, &paths.log_file);
    // Which lines of each conversation were already saved.
    step(
        &old.state_dir.join("archive"),
        &paths.state_dir.join("archive"),
    );
    let mut voices = false;
    for e in std::fs::read_dir(&old.models_dir)
        .into_iter()
        .flatten()
        .flatten()
    {
        voices |= step(&e.path(), &paths.models_dir.join(e.file_name()));
    }
    m.settings = settings;
    m.voices = voices;
    if settings {
        keep_transcripts_folder(paths);
    }

    if stopped {
        speech::remove_audio(&old);
        for f in [
            "speaking.pid",
            "speaking.lock",
            "menubar.lock",
            "download.lock",
        ] {
            let _ = std::fs::remove_file(old.state_dir.join(f));
        }
        let _ = std::fs::remove_file(crate::log::old_log(&old));
    }
    // Each goes only if it is empty.
    for d in [
        Some(old.config_dir.as_path()),
        Some(old.state_dir.as_path()),
        Some(old.models_dir.as_path()),
        old.models_dir.parent(),
    ] {
        let _ = d.map(std::fs::remove_dir);
    }
    Some(m)
}

/// Keep saving transcripts beside the earlier ones when the settings never
/// said where, because the default folder is named after the app.
fn keep_transcripts_folder(paths: &Paths) {
    let dir = paths
        .home
        .join("Documents")
        .join(OLD_NAME)
        .join("transcripts");
    let names_a_folder = std::fs::read_to_string(&paths.config_file)
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .is_none_or(|t| t.contains_key("archive_dir"));
    if names_a_folder || !dir.exists() {
        return;
    }
    if let Ok(mut cfg) = Config::load(paths) {
        cfg.archive_dir = dir;
        let _ = cfg.save(paths);
    }
}
