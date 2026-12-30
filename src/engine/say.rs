use super::Engine;
use crate::{ClaudibleError, Result};
use std::io::Write;
use std::process::{Command, Stdio};

/// macOS `say` engine.
pub struct SayEngine {
    voice: Option<String>,
    wpm: u32,
}

impl SayEngine {
    pub fn new(voice: Option<String>, wpm: u32) -> Self {
        Self { voice, wpm }
    }

    fn say(&self, chunk: &str) -> Result<std::process::ExitStatus> {
        let fail = |e: std::io::Error| {
            ClaudibleError::new(
                "Can't run the macOS `say` command",
                e.to_string(),
                "Check that /usr/bin/say exists; run `say -v ?` to list voices",
            )
        };
        let mut child = Command::new(crate::tools::system("/usr/bin/say"))
            .args(self.say_args())
            .stdin(Stdio::piped())
            .spawn()
            .map_err(fail)?;
        // Through a pipe, because other accounts on the Mac can see a running
        // program's arguments. A `say` that has already failed closes the pipe;
        // its exit status tells.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(plain(chunk).as_bytes());
        }
        child.wait().map_err(fail)
    }

    /// Arguments for one `say` invocation, which reads its text from stdin.
    pub fn say_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(v) = &self.voice {
            args.push("-v".to_string());
            args.push(v.clone());
        }
        args.push("-r".to_string());
        args.push(self.wpm.to_string());
        args.push("-f".to_string());
        args.push("-".to_string());
        args
    }
}

/// `[[...]]` is a command to macOS speech (pause, volume, pitch), not text.
fn plain(chunk: &str) -> String {
    let mut text = chunk.to_string();
    while text.contains("[[") {
        text = text.replace("[[", "[ [");
    }
    text
}

impl Engine for SayEngine {
    fn speak(&self, chunks: &[String]) -> Result<()> {
        let default = SayEngine::new(None, self.wpm);
        let mut voice = self;
        for chunk in chunks {
            let mut status = voice.say(chunk)?;
            // A voice removed from this Mac fails at once. Use the default one
            // rather than go silent. (No exit code means it was stopped.)
            if !status.success() && status.code().is_some() && voice.voice.is_some() {
                voice = &default;
                status = voice.say(chunk)?;
            }
            if !status.success() {
                return Err(ClaudibleError::new(
                    "`say` failed",
                    format!("it exited with {status}"),
                    "Check the voice name: run `say -v ?` to list installed voices",
                ));
            }
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        "say"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_without_voice() {
        let e = SayEngine::new(None, 200);
        assert_eq!(e.say_args(), ["-r", "200", "-f", "-"]);
    }

    #[test]
    fn args_with_voice() {
        let e = SayEngine::new(Some("Samantha".into()), 240);
        assert_eq!(e.say_args(), ["-v", "Samantha", "-r", "240", "-f", "-"]);
    }

    #[test]
    fn speech_commands_are_text() {
        assert_eq!(plain("a [[volm 0]] b"), "a [ [volm 0]] b");
        assert!(!plain("[[[x").contains("[["));
    }
}
