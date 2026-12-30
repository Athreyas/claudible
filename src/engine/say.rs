use super::Engine;
use crate::{ClaudibleError, Result};
use std::process::Command;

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
        Command::new("say")
            .args(self.say_args(chunk))
            .status()
            .map_err(|e| {
                ClaudibleError::new(
                    "Can't run the macOS `say` command",
                    e.to_string(),
                    "Check that /usr/bin/say exists; run `say -v ?` to list voices",
                )
            })
    }

    /// Arguments for one `say` invocation.
    pub fn say_args(&self, chunk: &str) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(v) = &self.voice {
            args.push("-v".to_string());
            args.push(v.clone());
        }
        args.push("-r".to_string());
        args.push(self.wpm.to_string());
        args.push("--".to_string());
        args.push(chunk.to_string());
        args
    }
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
        assert_eq!(e.say_args("hi"), ["-r", "200", "--", "hi"]);
    }

    #[test]
    fn args_with_voice() {
        let e = SayEngine::new(Some("Samantha".into()), 240);
        assert_eq!(
            e.say_args("hi"),
            ["-v", "Samantha", "-r", "240", "--", "hi"]
        );
    }

    #[test]
    fn args_text_starting_with_dash_is_after_separator() {
        let e = SayEngine::new(None, 200);
        let a = e.say_args("-v evil");
        assert_eq!(a[a.len() - 2], "--");
        assert_eq!(a[a.len() - 1], "-v evil");
    }
}
