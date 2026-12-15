use dialoguer::{Confirm, Select};
use std::io::IsTerminal;

/// Interactive questions, abstracted so tests can script the answers.
pub trait Prompter {
    fn confirm(&self, q: &str, default: bool) -> bool;
    /// Pick one option; `default` is the preselected index.
    fn choose(&self, q: &str, opts: &[&str], default: usize) -> usize;
    fn info(&self, msg: &str);
}

/// `Some(answer)`, or `None` when the prompt failed (never treated as consent).
pub fn resolve_confirm<E>(r: Result<bool, E>) -> Option<bool> {
    r.ok()
}

/// The chosen index, or `default` (the current setting) when the prompt failed.
pub fn resolve_choose<E>(r: Result<usize, E>, default: usize) -> usize {
    r.unwrap_or(default)
}

/// Terminal prompter. Without a terminal, or on interrupt, confirms answer
/// "no" (so nothing is changed without consent) and choices keep the default.
pub struct TtyPrompter;

impl Prompter for TtyPrompter {
    fn confirm(&self, q: &str, default: bool) -> bool {
        let result = if std::io::stdin().is_terminal() {
            Confirm::new().with_prompt(q).default(default).interact()
        } else {
            Err(std::io::Error::other("stdin is not a terminal").into())
        };
        match resolve_confirm(result) {
            Some(answer) => answer,
            None => {
                println!("skipped (non-interactive): {q}");
                false
            }
        }
    }

    fn choose(&self, q: &str, opts: &[&str], default: usize) -> usize {
        let result = if std::io::stdin().is_terminal() {
            Select::new()
                .with_prompt(q)
                .items(opts)
                .default(default)
                .interact()
        } else {
            Err(std::io::Error::other("stdin is not a terminal").into())
        };
        resolve_choose(result, default)
    }

    fn info(&self, msg: &str) {
        println!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_error_is_never_consent() {
        assert_eq!(resolve_confirm::<&str>(Ok(true)), Some(true));
        assert_eq!(resolve_confirm::<&str>(Ok(false)), Some(false));
        assert_eq!(resolve_confirm(Err("interrupted")), None);
    }

    #[test]
    fn choose_error_keeps_the_default_option() {
        assert_eq!(resolve_choose::<&str>(Ok(0), 1), 0);
        assert_eq!(resolve_choose::<&str>(Ok(1), 0), 1);
        assert_eq!(resolve_choose(Err("x"), 1), 1);
        assert_eq!(resolve_choose(Err("x"), 0), 0);
    }
}
