use console::{style, Term};
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, Select};
use std::io::IsTerminal;

/// Interactive questions, abstracted so tests can script the answers.
pub trait Prompter {
    fn confirm(&self, q: &str, default: bool) -> bool;
    /// Like `confirm`, but `None` when nobody answered (no terminal, or
    /// interrupted), so a setting can be left as it is.
    fn answer(&self, q: &str, default: bool) -> Option<bool> {
        Some(self.confirm(q, default))
    }
    /// Pick one option; `default` is the preselected index.
    fn choose(&self, q: &str, opts: &[&str], default: usize) -> usize;
    fn info(&self, msg: &str);

    // Presentation helpers. The defaults print plain lines through `info`, so
    // scripted test prompters see the same text the terminal shows.

    /// The opening title.
    fn banner(&self) {
        self.info("Welcome to sezit: it makes Claude Code speak its replies.");
        self.info(crate::SAID);
    }
    /// Start of a numbered section.
    fn step(&self, _n: usize, _total: usize, _title: &str) {}
    /// Something that worked.
    fn ok(&self, msg: &str) {
        self.info(msg);
    }
    /// Something that needs attention but does not stop setup.
    fn warn(&self, msg: &str) {
        self.info(&format!("Warning: {msg}"));
    }
    /// Download progress, 0 to 100.
    fn progress(&self, label: &str, pct: u64) {
        self.info(&format!("{label}: {pct}%"));
    }
    /// Closing summary: settings, then suggested next commands.
    fn summary(&self, rows: &[(&str, String)], next: &[(&str, &str)]) {
        let r: Vec<String> = rows.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        self.info(&format!("Done. {}.", r.join(". ")));
        for (cmd, what) in next {
            self.info(&format!("{what}: {cmd}"));
        }
    }
}

/// `Some(answer)`, or `None` when the prompt failed (never treated as consent).
pub fn resolve_confirm<E>(r: Result<bool, E>) -> Option<bool> {
    r.ok()
}

/// The chosen index, or `default` (the current setting) when the prompt failed.
pub fn resolve_choose<E>(r: Result<usize, E>, default: usize) -> usize {
    r.unwrap_or(default)
}

/// The question style: dialoguer's colourful theme, indented to line up
/// with the rest of the setup output.
fn theme() -> ColorfulTheme {
    ColorfulTheme {
        prompt_prefix: style("  ?".to_string()).for_stderr().color256(208).bold(),
        success_prefix: style("  \u{2713}".to_string()).for_stderr().green().bold(),
        error_prefix: style("  \u{2717}".to_string()).for_stderr().red().bold(),
        active_item_prefix: style("  \u{276F}".to_string()).for_stderr().color256(208),
        inactive_item_prefix: style("   ".to_string()).for_stderr(),
        ..ColorfulTheme::default()
    }
}

/// Terminal prompter. Without a terminal, or on interrupt, confirms answer
/// "no" (so nothing is changed without consent) and choices keep the default.
pub struct TtyPrompter;

impl Prompter for TtyPrompter {
    fn confirm(&self, q: &str, default: bool) -> bool {
        self.answer(q, default).unwrap_or(false)
    }

    fn answer(&self, q: &str, default: bool) -> Option<bool> {
        let result = if std::io::stdin().is_terminal() {
            Confirm::with_theme(&theme())
                .with_prompt(q)
                .default(default)
                .interact()
        } else {
            Err(std::io::Error::other("stdin is not a terminal").into())
        };
        let answer = resolve_confirm(result);
        if answer.is_none() {
            println!("skipped (non-interactive): {q}");
        }
        answer
    }

    fn choose(&self, q: &str, opts: &[&str], default: usize) -> usize {
        let result = if std::io::stdin().is_terminal() {
            Select::with_theme(&theme())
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
        println!("  {}", style(msg).dim());
    }

    fn banner(&self) {
        let rule = style("\u{2500}".repeat(46)).color256(208).dim();
        println!();
        println!(
            "  {}  {}",
            style("\u{1F50A} sezit").color256(208).bold(),
            style(concat!("v", env!("CARGO_PKG_VERSION"))).dim()
        );
        println!("  {}", style("Give Claude Code a voice.").italic());
        println!("  {}", style(crate::SAID).dim());
        println!("  {rule}");
    }

    fn step(&self, n: usize, total: usize, title: &str) {
        println!();
        println!(
            "  {} {}",
            style(format!("{n}/{total}")).color256(208).bold(),
            style(title).bold()
        );
    }

    fn ok(&self, msg: &str) {
        println!("  {} {msg}", style("\u{2713}").green().bold());
    }

    fn warn(&self, msg: &str) {
        println!("  {} {}", style("!").yellow().bold(), style(msg).yellow());
    }

    fn progress(&self, label: &str, pct: u64) {
        let term = Term::stdout();
        if !term.is_term() {
            if pct.is_multiple_of(10) {
                println!("  {label}: {pct}%");
            }
            return;
        }
        const WIDTH: u64 = 28;
        let full = (pct.min(100) * WIDTH / 100) as usize;
        let bar = format!(
            "{}{}",
            style("\u{2588}".repeat(full)).color256(208),
            style("\u{2591}".repeat(WIDTH as usize - full)).dim()
        );
        let _ = term.clear_line();
        print!("\r  {} {bar} {pct:>3}%", style(label).bold());
        let _ = std::io::Write::flush(&mut std::io::stdout());
        if pct >= 100 {
            println!();
        }
    }

    fn summary(&self, rows: &[(&str, String)], next: &[(&str, &str)]) {
        let rule = style("\u{2500}".repeat(46)).color256(208).dim();
        println!();
        println!("  {rule}");
        println!("  {}", style("\u{2728} All set").green().bold());
        println!();
        let w = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
        for (k, v) in rows {
            println!("    {}  {v}", style(format!("{k:<w$}")).dim());
        }
        println!();
        println!("  {}", style("Next").bold());
        let w = next.iter().map(|(c, _)| c.len()).max().unwrap_or(0);
        for (cmd, what) in next {
            println!(
                "    {}  {}",
                style(format!("{cmd:<w$}")).cyan(),
                style(what).dim()
            );
        }
        println!();
    }
}

/// Honour NO_COLOR (https://no-color.org) for every styled line.
pub fn apply_color_preference() {
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        console::set_colors_enabled(false);
        console::set_colors_enabled_stderr(false);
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
