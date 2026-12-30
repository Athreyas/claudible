//! What the settings window says for a given state. Pure, like `model`.
use super::actions::{Action, DownloadStatus, Health, JobStatus, UpdateCheck};
use super::model::{Connection, MenuState};
use crate::config::EngineKind;
use crate::heard::Outcome;
use crate::hooks::Blocked;
use crate::upgrade::{InstallKind, Renewal};
use std::path::Path;

/// A line of text about something under way, and the button beside it.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub text: String,
    /// `None` while there is nothing to press.
    pub button: Option<(&'static str, Action)>,
    pub percent: Option<u8>,
}

fn offer(text: impl Into<String>, button: Option<(&'static str, Action)>) -> Offer {
    Offer {
        text: text.into(),
        button,
        percent: None,
    }
}

/// Above the list of voices: what the natural voices still need, if anything.
pub fn natural_voices(s: &MenuState) -> Option<Offer> {
    if s.model_installed {
        return s.espeak_missing.then(|| match &s.espeak_job {
            _ if s.no_brew => offer(
                "They need a small helper called espeak-ng. Homebrew installs it, and Homebrew isn't on this Mac. Until then, the system voice is used.",
                Some(("Get Homebrew", Action::GetHomebrew)),
            ),
            JobStatus::Running => offer("Installing espeak-ng\u{2026}", None),
            JobStatus::Failed(why) => offer(
                format!("espeak-ng still doesn't work: {why}"),
                Some(("Try Again", Action::InstallEspeak)),
            ),
            JobStatus::Idle if s.espeak_broken => offer(
                "Their helper, espeak-ng, is on this Mac but doesn't work. Until it does, the system voice is used.",
                Some(("Repair", Action::InstallEspeak)),
            ),
            JobStatus::Idle => offer(
                "They need a small helper called espeak-ng. Until then, the system voice is used.",
                Some(("Install", Action::InstallEspeak)),
            ),
        });
    }
    Some(match &s.download {
        DownloadStatus::Running(p) => Offer {
            percent: Some(*p),
            ..offer(format!("Downloading\u{2026} {p}%"), None)
        },
        DownloadStatus::Failed(why) => offer(
            format!("The download stopped: {why}"),
            Some(("Try Again", Action::DownloadKokoro)),
        ),
        DownloadStatus::Idle => offer(
            "They sound much more like a person. A one-time download of 350 MB.",
            Some(("Download", Action::DownloadKokoro)),
        ),
    })
}

pub fn updates(s: &MenuState) -> Offer {
    match (&s.upgrade_job, &s.update) {
        (JobStatus::Running, _) => offer("Installing. The app reopens when it is ready.", None),
        (JobStatus::Failed(why), Some(_)) => offer(
            format!("The update did not finish: {why}"),
            Some(("Try Again", Action::Upgrade)),
        ),
        (_, Some(v)) => match s.renewal {
            Renewal::Itself => offer(
                format!("Version {v} is ready to install."),
                Some(("Update", Action::Upgrade)),
            ),
            Renewal::Download => offer(
                format!("Version {v} is out. Drag it over this copy in Applications."),
                Some(("Download", Action::OpenDownloads)),
            ),
            Renewal::ByHand(how) => offer(format!("Version {v} is out. {how}"), None),
        },
        (_, None) => match s.update_check {
            UpdateCheck::Never => offer(
                "Not checked since the app was opened.",
                Some(("Check Now", Action::CheckUpdates)),
            ),
            UpdateCheck::Checking => offer("Checking\u{2026}", None),
            UpdateCheck::Done => offer(
                "This is the newest version.",
                Some(("Check Again", Action::CheckUpdates)),
            ),
            UpdateCheck::Failed => offer(
                "Couldn't look up the newest version. Try again later.",
                Some(("Try Again", Action::CheckUpdates)),
            ),
        },
    }
}

pub fn health(s: &MenuState) -> Offer {
    match &s.health {
        Health::Unknown => offer(
            "Tests the connection, the voices and the permissions.",
            Some(("Check Now", Action::CheckHealth)),
        ),
        Health::Checking => offer("Checking\u{2026}", None),
        Health::Good => offer(
            "The connection, the voices and the permissions all work.",
            Some(("All Good", Action::CheckHealth)),
        ),
        Health::Bad(first, n, repair) => {
            let button = match repair {
                Some(r) => ("Fix", Action::Repair(*r)),
                None => ("Check Again", Action::CheckHealth),
            };
            let text = match n {
                1 => first.clone(),
                n => format!("{n} problems. The first: {first}"),
            };
            offer(text, Some(button))
        }
    }
}

/// A natural voice is chosen, but something it needs is missing.
pub fn stand_in(s: &MenuState) -> bool {
    s.engine == EngineKind::Kokoro && (s.espeak_missing || !s.model_installed)
}

/// Whether replies are read aloud, and what to do if not: a title, then the
/// line under it with its button. `when` puts a time into words.
pub fn connection(s: &MenuState, when: impl Fn(u64) -> String) -> (&'static str, Offer) {
    let connect = |text: String, button| offer(text, Some((button, Action::Connect)));
    match s.connection {
        Connection::OldName => (
            "Claudible is still here",
            connect(
                "It's this app's old name. Moving over keeps your settings and voices.".into(),
                "Move Over",
            ),
        ),
        Connection::None => (
            "Not connected",
            connect(
                "Connect to have replies in Claude Code read aloud.".into(),
                "Connect",
            ),
        ),
        Connection::Gone => (
            "Connected to a copy that's gone",
            connect(
                "Claude Code still runs a copy that was removed, so nothing is read aloud.".into(),
                "Use This Copy",
            ),
        ),
        Connection::Elsewhere => (
            "Connected to another copy",
            connect(
                "Claude Code reads replies with a different copy on this Mac.".into(),
                "Use This Copy",
            ),
        ),
        Connection::Here => match (s.blocked, s.muted, &s.heard) {
            (Some(Blocked::Organization), ..) => (
                "Claude Code isn't allowed to use it",
                offer(
                    "Your organization's Claude Code settings only allow its own hooks. Whoever manages them can allow this app.",
                    None,
                ),
            ),
            (Some(Blocked::Off), ..) => (
                "Hooks are off in Claude Code",
                offer(
                    "Take \u{201C}disableAllHooks\u{201D} out of Claude Code's settings file. Until then nothing is read aloud.",
                    None,
                ),
            ),
            (_, true, _) => (
                "Connected, but muted",
                offer(
                    "Replies arrive and aren't read aloud.",
                    Some(("Unmute", Action::ToggleMute)),
                ),
            ),
            (.., None) => (
                "Connected, no reply yet",
                connect(
                    "Ask Claude Code something. A session that was already open may need a restart first.".into(),
                    "Reconnect",
                ),
            ),
            (.., Some(h)) => {
                let at = when(h.at);
                (
                    "Connected",
                    connect(
                        match &h.outcome {
                            Outcome::Read if stand_in(s) => {
                                format!("Last reply read aloud: {at}, in the Mac's own voice.")
                            }
                            Outcome::Read => format!("Last reply read aloud: {at}."),
                            Outcome::Muted => format!("The last reply came while muted: {at}."),
                            Outcome::Nothing => {
                                format!("The last reply had nothing to read aloud: {at}.")
                            }
                            Outcome::Failed(why) => {
                                format!("The last reply couldn't be read aloud. {why}")
                            }
                        },
                        "Reconnect",
                    ),
                )
            }
        },
    }
}

pub fn sentences(n: u8) -> String {
    format!("{n} sentence{}", if n == 1 { "" } else { "s" })
}

/// A folder the way Finder shows one: `Documents › notes`.
pub fn folder(dir: &Path, home: &Path) -> String {
    match dir.strip_prefix(home) {
        Ok(rest) if rest.components().next().is_some() => rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" \u{203A} "),
        _ => dir.display().to_string(),
    }
}

/// How the program was installed, and how to remove the program itself.
pub fn installed_with(kind: &InstallKind) -> (&'static str, &'static str) {
    match kind {
        InstallKind::Cargo(_) => ("cargo install", "run `cargo uninstall sezit` in Terminal"),
        InstallKind::Homebrew => ("Homebrew", "run `brew uninstall sezit` in Terminal"),
        InstallKind::App => ("Mac app", "move it to the Trash"),
        InstallKind::Other => ("Copied or built by hand", "delete its file"),
    }
}

/// `Heart (American Woman)` -> `Heart`, `American Woman`.
pub fn name_and_kind(label: &str) -> (&str, &str) {
    match label.split_once(" (") {
        Some((name, kind)) => (name, kind.strip_suffix(')').unwrap_or(kind)),
        None => (label, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::Repair;

    #[test]
    fn natural_voices_are_offered_until_they_can_speak() {
        let mut s = MenuState::default();
        let o = natural_voices(&s).unwrap();
        assert_eq!(o.button, Some(("Download", Action::DownloadKokoro)));
        s.download = DownloadStatus::Running(40);
        let o = natural_voices(&s).unwrap();
        assert_eq!((o.button, o.percent), (None, Some(40)));
        s.download = DownloadStatus::Failed("no space left".into());
        assert!(natural_voices(&s).unwrap().text.contains("no space left"));
        s.model_installed = true;
        s.espeak_missing = true;
        let o = natural_voices(&s).unwrap();
        assert_eq!(o.button, Some(("Install", Action::InstallEspeak)));
        s.espeak_broken = true;
        let o = natural_voices(&s).unwrap();
        assert_eq!(o.button, Some(("Repair", Action::InstallEspeak)));
        s.no_brew = true;
        let o = natural_voices(&s).unwrap();
        assert_eq!(o.button, Some(("Get Homebrew", Action::GetHomebrew)));
        s.espeak_missing = false;
        assert_eq!(natural_voices(&s), None);
    }

    #[test]
    fn updates_offer_one_next_step() {
        let mut s = MenuState::default();
        assert_eq!(updates(&s).button.unwrap().1, Action::CheckUpdates);
        s.update_check = UpdateCheck::Checking;
        assert_eq!(updates(&s).button, None);
        s.update_check = UpdateCheck::Done;
        s.update = Some("9.9.9".into());
        let o = updates(&s);
        assert!(o.text.contains("9.9.9"));
        assert_eq!(o.button, Some(("Update", Action::Upgrade)));
        s.upgrade_job = JobStatus::Running;
        assert_eq!(updates(&s).button, None);
        s.upgrade_job = JobStatus::Failed("offline".into());
        assert!(updates(&s).text.contains("offline"));
    }

    #[test]
    fn each_kind_of_copy_says_how_it_gets_a_new_version() {
        let with = |kind: InstallKind| {
            updates(&MenuState {
                update: Some("9.9.9".into()),
                renewal: kind.renewal(),
                ..MenuState::default()
            })
        };
        let button = |kind| with(kind).button.map(|(_, a)| a);
        assert_eq!(
            button(InstallKind::Cargo("/c".into())),
            Some(Action::Upgrade)
        );
        assert_eq!(button(InstallKind::App), Some(Action::OpenDownloads));
        assert_eq!(button(InstallKind::Homebrew), None);
        assert!(with(InstallKind::Homebrew).text.contains("brew upgrade"));
    }

    #[test]
    fn health_names_the_first_problem() {
        let mut s = MenuState {
            health: Health::Bad("Stop hook installed.".into(), 3, Some(Repair::Hooks)),
            ..MenuState::default()
        };
        let o = health(&s);
        assert!(o.text.starts_with("3 problems"));
        assert_eq!(o.button, Some(("Fix", Action::Repair(Repair::Hooks))));
        s.health = Health::Bad("One thing".into(), 1, None);
        let o = health(&s);
        assert_eq!(o.text, "One thing");
        assert_eq!(o.button, Some(("Check Again", Action::CheckHealth)));
    }

    #[test]
    fn folders_and_names_read_like_the_mac() {
        let home = Path::new("/Users/me");
        assert_eq!(
            folder(Path::new("/Users/me/Documents/a"), home),
            "Documents \u{203A} a"
        );
        assert_eq!(folder(home, home), "/Users/me");
        assert_eq!(folder(Path::new("/Volumes/x"), home), "/Volumes/x");
        assert_eq!(
            name_and_kind("Eddy (English (UK))"),
            ("Eddy", "English (UK)")
        );
        assert_eq!(name_and_kind("Fred"), ("Fred", ""));
        assert_eq!(
            (sentences(1), sentences(3)),
            ("1 sentence".into(), "3 sentences".into())
        );
    }

    #[test]
    fn the_connection_says_why_it_is_quiet() {
        use crate::heard::{Heard, Outcome};
        let mut s = MenuState::default();
        let say = |s: &MenuState| {
            let (title, o) = connection(s, |at| format!("at {at}"));
            (title, o.text, o.button.map(|(_, a)| a))
        };
        let (_, text, _) = say(&s);
        assert!(text.contains("Ask Claude Code something"), "{text}");
        s.heard = Some(Heard {
            at: 7,
            outcome: Outcome::Read,
        });
        assert_eq!(say(&s).1, "Last reply read aloud: at 7.");
        s.engine = EngineKind::Kokoro;
        s.model_installed = true;
        s.espeak_missing = true;
        assert!(say(&s).1.contains("own voice"));
        s.espeak_missing = false;
        assert_eq!(say(&s).1, "Last reply read aloud: at 7.");
        s.muted = true;
        assert_eq!(say(&s).2, Some(Action::ToggleMute));
        s.blocked = Some(Blocked::Organization);
        assert_eq!(say(&s).2, None);
        s.connection = Connection::Gone;
        assert_eq!(say(&s).2, Some(Action::Connect));
    }
}
