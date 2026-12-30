//! Keyboard shortcuts for stop, repeat and mute. Pure parsing and display;
//! the menu-bar app registers them as global hotkeys.
//!
//! A shortcut is written as modifiers and one key joined by `+`, for example
//! `ctrl+alt+s` or `cmd+shift+f5`. `off` disables it.
use crate::{ClaudibleError, Result};
use std::str::FromStr;

pub const DEFAULT_STOP: &str = "ctrl+alt+s";
pub const DEFAULT_REPEAT: &str = "ctrl+alt+r";
pub const DEFAULT_MUTE: &str = "ctrl+alt+m";
pub const OFF: &str = "off";

/// Modifiers in display and canonical order: macOS writes ⌃⌥⇧⌘.
const MODS: [(&str, &[&str], &str); 4] = [
    ("ctrl", &["ctrl", "control"], "\u{2303}"),
    ("alt", &["alt", "option", "opt"], "\u{2325}"),
    ("shift", &["shift"], "\u{21E7}"),
    ("cmd", &["cmd", "command", "super", "meta"], "\u{2318}"),
];

fn bad(value: &str, why: impl Into<String>) -> ClaudibleError {
    ClaudibleError::new(
        format!("'{value}' is not a usable shortcut"),
        why,
        "Write modifiers and one key joined by +, for example ctrl+alt+s or cmd+shift+f5, or off to disable it",
    )
}

fn valid_key(k: &str) -> bool {
    let single = k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric());
    let function = k
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n));
    single || function
}

/// The key names `parse` takes, by the code macOS gives the key. By place and
/// not by letter, because that is how a global shortcut is registered.
pub fn key_name(code: u16) -> Option<&'static str> {
    Some(match code {
        0 => "a",
        11 => "b",
        8 => "c",
        2 => "d",
        14 => "e",
        3 => "f",
        5 => "g",
        4 => "h",
        34 => "i",
        38 => "j",
        40 => "k",
        37 => "l",
        46 => "m",
        45 => "n",
        31 => "o",
        35 => "p",
        12 => "q",
        15 => "r",
        1 => "s",
        17 => "t",
        32 => "u",
        9 => "v",
        13 => "w",
        7 => "x",
        16 => "y",
        6 => "z",
        29 => "0",
        18 => "1",
        19 => "2",
        20 => "3",
        21 => "4",
        23 => "5",
        22 => "6",
        26 => "7",
        28 => "8",
        25 => "9",
        122 => "f1",
        120 => "f2",
        99 => "f3",
        118 => "f4",
        96 => "f5",
        97 => "f6",
        98 => "f7",
        100 => "f8",
        101 => "f9",
        109 => "f10",
        103 => "f11",
        111 => "f12",
        _ => return None,
    })
}

/// Normalise a shortcut. `Ok(None)` means disabled (`off`, `none` or empty).
/// The result is lowercase with modifiers in a fixed order, e.g. `ctrl+alt+s`.
pub fn parse(value: &str) -> Result<Option<String>> {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty() || v == OFF || v == "none" {
        return Ok(None);
    }
    let parts: Vec<&str> = v.split('+').map(str::trim).collect();
    let (key, mods) = parts.split_last().expect("split yields at least one part");
    if !valid_key(key) {
        return Err(bad(value, "the key must be a letter, a digit or F1 to F12"));
    }
    let mut seen = [false; 4];
    for m in mods {
        let Some(i) = MODS.iter().position(|(_, names, _)| names.contains(m)) else {
            return Err(bad(
                value,
                format!("'{m}' is not a modifier (use ctrl, alt, shift or cmd)"),
            ));
        };
        seen[i] = true;
    }
    // Shift alone would steal ordinary typing (shift+s is just "S").
    if !(seen[0] || seen[1] || seen[3]) {
        return Err(bad(
            value,
            "it needs ctrl, alt or cmd so it never replaces normal typing",
        ));
    }
    let mut out: Vec<&str> = MODS
        .iter()
        .zip(seen)
        .filter(|(_, on)| *on)
        .map(|((name, _, _), _)| *name)
        .collect();
    out.push(key);
    let canonical = out.join("+");
    global_hotkey::hotkey::HotKey::from_str(&canonical).map_err(|e| bad(value, e.to_string()))?;
    Ok(Some(canonical))
}

/// macOS-style label for a canonical shortcut, e.g. `ctrl+alt+s` -> `⌃⌥S`.
pub fn pretty(canonical: &str) -> String {
    let mut out = String::new();
    for part in canonical.split('+') {
        match MODS.iter().find(|(name, _, _)| *name == part) {
            Some((_, _, sym)) => out.push_str(sym),
            None => out.push_str(&part.to_ascii_uppercase()),
        }
    }
    out
}

/// The three configurable shortcuts; `None` is disabled.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Shortcuts {
    pub stop: Option<String>,
    pub repeat: Option<String>,
    pub mute: Option<String>,
}

impl Shortcuts {
    /// From config strings. An invalid value (hand-edited file) is treated
    /// as disabled rather than failing the menu bar.
    pub fn from_config(stop: &str, repeat: &str, mute: &str) -> Shortcuts {
        let p = |s: &str| parse(s).ok().flatten();
        Shortcuts {
            stop: p(stop),
            repeat: p(repeat),
            mute: p(mute),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_case_aliases_and_order() {
        assert_eq!(
            parse("Option+Control+S").unwrap().as_deref(),
            Some("ctrl+alt+s")
        );
        assert_eq!(
            parse(" cmd + shift + F5 ").unwrap().as_deref(),
            Some("shift+cmd+f5")
        );
        assert_eq!(parse("ctrl+alt+7").unwrap().as_deref(), Some("ctrl+alt+7"));
    }

    #[test]
    fn off_and_empty_disable() {
        for v in ["off", "OFF", "none", "", "  "] {
            assert_eq!(parse(v).unwrap(), None, "{v:?}");
        }
    }

    #[test]
    fn rejects_unsafe_or_malformed() {
        for v in [
            "s",
            "shift+s",
            "ctrl+",
            "ctrl+alt+space",
            "hyper+s",
            "ctrl+f13",
            "ctrl+ab",
        ] {
            let e = parse(v).unwrap_err();
            assert!(e.fix.contains("ctrl+alt+s"), "{v}: {}", e.fix);
        }
    }

    #[test]
    fn every_key_code_names_a_usable_key_once() {
        let names: Vec<_> = (0..=255).filter_map(key_name).collect();
        assert_eq!(names.len(), 26 + 10 + 12);
        for n in &names {
            assert!(parse(&format!("ctrl+{n}")).is_ok(), "{n}");
            assert_eq!(names.iter().filter(|m| *m == n).count(), 1, "{n}");
        }
    }

    #[test]
    fn defaults_are_valid() {
        for d in [DEFAULT_STOP, DEFAULT_REPEAT, DEFAULT_MUTE] {
            assert_eq!(parse(d).unwrap().as_deref(), Some(d));
        }
    }

    #[test]
    fn pretty_uses_mac_symbols() {
        assert_eq!(pretty("ctrl+alt+s"), "\u{2303}\u{2325}S");
        assert_eq!(pretty("shift+cmd+f5"), "\u{21E7}\u{2318}F5");
    }

    #[test]
    fn invalid_config_value_is_disabled_not_fatal() {
        let s = Shortcuts::from_config("ctrl+alt+s", "garbage", "off");
        assert_eq!(s.stop.as_deref(), Some("ctrl+alt+s"));
        assert_eq!((s.repeat, s.mute), (None, None));
    }
}
