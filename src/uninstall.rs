use crate::login_item::{self, LaunchCtl};
use crate::paths::Paths;
use crate::{hooks, speech, ClaudibleError, Result};
use std::path::Path;

fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(ClaudibleError::new(
            format!("Can't remove {}", path.display()),
            e.to_string(),
            "Delete it by hand",
        )),
    }
}

/// Remove claudible's hooks, login item and own files. Never touches the
/// transcript archive. `purge` also removes downloaded models.
pub fn run_uninstall(
    paths: &Paths,
    purge: bool,
    restore_backup: bool,
    ctl: &dyn LaunchCtl,
) -> Result<()> {
    let mut failures: Vec<ClaudibleError> = Vec::new();
    let mut note = |r: Result<()>| {
        if let Err(e) = r {
            failures.push(e);
        }
    };
    let _ = speech::stop(paths);
    note(hooks::uninstall(&paths.claude_settings, restore_backup));
    note(login_item::disable(&paths.launch_agents, ctl));

    // Only named files, so a user archive living under these dirs survives.
    for f in [
        &paths.config_file,
        &paths.mute_flag,
        &paths.state_dir.join("speaking.pid"),
        &paths.log_file,
        &paths.last_reply,
    ] {
        note(remove_file(f));
    }
    // Removes only if empty.
    let _ = std::fs::remove_dir(&paths.config_dir);
    let _ = std::fs::remove_dir(&paths.state_dir);

    if purge && paths.models_dir.exists() {
        note(std::fs::remove_dir_all(&paths.models_dir).map_err(|e| {
            ClaudibleError::new(
                format!("Can't remove {}", paths.models_dir.display()),
                e.to_string(),
                "Delete the folder by hand",
            )
        }));
    }
    match failures.len() {
        0 => Ok(()),
        1 => Err(failures.remove(0)),
        n => Err(ClaudibleError::new(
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
