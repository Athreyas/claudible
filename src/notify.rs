//! macOS notifications via `osascript`. Text is escaped so it can never
//! inject AppleScript.
use std::process::{Command, Stdio};

/// Shows a notification. Never blocks and never fails the caller.
pub trait Notifier {
    fn notify(&self, title: &str, body: &str);
}

const MAX_CHARS: usize = 400;

/// Make `s` safe inside an AppleScript double-quoted string: control chars
/// (newlines, tabs, ...) become spaces, backslashes and quotes are escaped.
fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().take(MAX_CHARS) {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The one-line AppleScript that shows a notification.
pub fn display_script(title: &str, body: &str) -> String {
    format!(
        "display notification \"{}\" with title \"{}\"",
        escape(body),
        escape(title)
    )
}

pub struct OsascriptNotifier;

impl Notifier for OsascriptNotifier {
    fn notify(&self, title: &str, body: &str) {
        let child = Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(display_script(title, body))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut c) = child {
            // Reap it off-thread so the caller never waits and no zombie remains.
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}
