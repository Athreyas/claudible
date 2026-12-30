use crate::login_item::{self, LaunchCtl};
use crate::paths::Paths;
use crate::{hooks, speech, Result, SezitError};
use std::path::Path;

fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SezitError::new(
            format!("Can't remove {}", path.display()),
            e.to_string(),
            "Delete it by hand",
        )),
    }
}

/// The archive's bookkeeping (which lines were saved), not the transcripts.
fn remove_archive_state(dir: &Path) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".json") || name.ends_with(".json.corrupt") {
            remove_file(&e.path())?;
        }
    }
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

/// Remove sezit's hooks, login item and own files. Never touches the
/// transcript archive. `purge` also removes downloaded models.
pub fn run_uninstall(
    paths: &Paths,
    purge: bool,
    restore_backup: bool,
    ctl: &dyn LaunchCtl,
) -> Result<()> {
    let mut failures: Vec<SezitError> = Vec::new();
    let mut note = |r: Result<()>| {
        if let Err(e) = r {
            failures.push(e);
        }
    };
    let _ = speech::stop(paths);
    note(hooks::uninstall(&paths.claude_settings, restore_backup));
    note(login_item::disable(&paths.launch_agents, ctl));
    // One started by hand is not launchd's to stop.
    if !crate::upgrade::stop_menubar(paths) {
        note(Err(SezitError::new(
            "The menu-bar app is still running",
            "it did not quit",
            "Quit it from its menu",
        )));
    }
    speech::remove_audio(paths);
    note(remove_archive_state(&paths.state_dir.join("archive")));

    // Only named files, so a user archive living under these dirs survives.
    for f in [
        &paths.config_file,
        &paths.config_file.with_extension("toml.broken"),
        &paths.mute_flag,
        &paths.state_dir.join("speaking.pid"),
        &paths.state_dir.join("speaking.lock"),
        &paths.state_dir.join("menubar.lock"),
        &paths.state_dir.join("download.lock"),
        &paths.log_file,
        &crate::log::old_log(paths),
        &paths.last_reply,
        &paths.state_dir.join("heard.json"),
        &paths.state_dir.join("espeak.json"),
    ] {
        note(remove_file(f));
    }
    // Removes only if empty.
    let _ = std::fs::remove_dir(&paths.config_dir);
    let _ = std::fs::remove_dir(&paths.state_dir);

    if purge && paths.models_dir.exists() {
        note(std::fs::remove_dir_all(&paths.models_dir).map_err(|e| {
            SezitError::new(
                format!("Can't remove {}", paths.models_dir.display()),
                e.to_string(),
                "Delete the folder by hand",
            )
        }));
    }
    match failures.len() {
        0 => Ok(()),
        1 => Err(failures.remove(0)),
        n => Err(SezitError::new(
            format!("Uninstall finished with {n} problems (everything else was done)"),
            failures
                .iter()
                .map(|e| format!("{}: {}", e.what, e.why))
                .collect::<Vec<_>>()
                .join("; "),
            failures
                .iter()
                .map(|e| e.fix.clone())
                .collect::<Vec<_>>()
                .join("; "),
        )),
    }
}
