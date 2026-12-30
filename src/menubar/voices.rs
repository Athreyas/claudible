//! Voice lists for the menu. Cached so polling never re-runs `say` or re-reads
//! the Kokoro voices file unless the engine or model state changes.
use crate::engine::kokoro::voices::list_voices;
use crate::models::{self, ModelFiles};
use crate::paths::Paths;
use std::process::Command;
use std::time::{Duration, Instant};

pub const SYSTEM_DEFAULT: &str = "System Default";

/// macOS sound-effect voices (singing, bells, robots). Useless for reading
/// replies, so lists hide them unless asked for everything.
pub const NOVELTY: [&str; 15] = [
    "Albert",
    "Bad News",
    "Bahh",
    "Bells",
    "Boing",
    "Bubbles",
    "Cellos",
    "Good News",
    "Jester",
    "Organ",
    "Superstar",
    "Trinoids",
    "Whisper",
    "Wobble",
    "Zarvox",
];

pub fn is_novelty(name: &str) -> bool {
    NOVELTY.contains(&name)
}

/// Kokoro names start with a language letter and a gender letter: `a` is
/// American English and `b` British English (`af_heart`, `bm_george`).
/// Replies are English, so other languages are hidden unless asked for.
pub fn is_english_kokoro(name: &str) -> bool {
    ["af_", "am_", "bf_", "bm_"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// The English voices inside the pinned `voices-v1.0.bin` (its SHA-256 is
/// checked at download), so the menu can show them before the download.
pub const KOKORO_ENGLISH: [&str; 28] = [
    "af_alloy",
    "af_aoede",
    "af_bella",
    "af_heart",
    "af_jessica",
    "af_kore",
    "af_nicole",
    "af_nova",
    "af_river",
    "af_sarah",
    "af_sky",
    "am_adam",
    "am_echo",
    "am_eric",
    "am_fenrir",
    "am_liam",
    "am_michael",
    "am_onyx",
    "am_puck",
    "am_santa",
    "bf_alice",
    "bf_emma",
    "bf_isabella",
    "bf_lily",
    "bm_daniel",
    "bm_fable",
    "bm_george",
    "bm_lewis",
];

/// The most natural-sounding English Kokoro voices, best first, following
/// the quality grades in the Kokoro model card (VOICES.md).
pub const KOKORO_RECOMMENDED: [&str; 9] = [
    "af_heart",
    "af_bella",
    "af_nicole",
    "bf_emma",
    "am_michael",
    "am_fenrir",
    "am_puck",
    "bm_george",
    "bm_fable",
];

/// Whether `name` has the shape of a Kokoro voice: `af_heart`, `jf_alpha`.
pub fn is_kokoro_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() > 3 && b[0].is_ascii_lowercase() && matches!(b[1], b'f' | b'm') && b[2] == b'_'
}

/// Whether macOS has a system voice called `name`, in any language. True when
/// the list can't be read, so a check never cries wolf.
pub fn say_voice_exists(name: &str) -> bool {
    match Command::new("/usr/bin/say").args(["-v", "?"]).output() {
        Ok(o) if o.status.success() => listed(&String::from_utf8_lossy(&o.stdout), name),
        _ => true,
    }
}

fn listed(out: &str, name: &str) -> bool {
    out.lines().any(|l| {
        l.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    })
}

/// Friendly label: `af_heart` -> `Heart (American Woman)`. Other names are
/// returned unchanged.
pub fn kokoro_label(name: &str) -> String {
    let mut chars = name.chars();
    let (Some(lang), Some(sex), Some('_')) = (chars.next(), chars.next(), chars.next()) else {
        return name.to_string();
    };
    let accent = match lang {
        'a' => "American",
        'b' => "British",
        _ => return name.to_string(),
    };
    let who = match sex {
        'f' => "Woman",
        'm' => "Man",
        _ => return name.to_string(),
    };
    let rest: String = chars.collect();
    let mut first = rest.chars();
    let Some(c) = first.next() else {
        return name.to_string();
    };
    format!("{}{} ({accent} {who})", c.to_uppercase(), first.as_str())
}

/// Split Kokoro voices into (recommended, in quality order; the rest, as given).
pub fn kokoro_split(voices: &[String]) -> (Vec<String>, Vec<String>) {
    let rec: Vec<String> = KOKORO_RECOMMENDED
        .iter()
        .filter(|r| voices.iter().any(|v| v == *r))
        .map(|r| r.to_string())
        .collect();
    let rest = voices
        .iter()
        .filter(|v| !rec.contains(v))
        .cloned()
        .collect();
    (rec, rest)
}

/// Speaking voices for `say`: English, novelty voices dropped unless `all`.
pub fn say_voices(all: bool) -> Vec<String> {
    system_voices()
        .into_iter()
        .filter(|v| all || !is_novelty(v))
        .collect()
}

/// Kokoro voices from the downloaded voices file (empty if not installed),
/// English only unless `all`.
pub fn kokoro_voices(paths: &Paths, all: bool) -> Vec<String> {
    list_voices(&ModelFiles {
        model: paths.models_dir.join(models::PINNED[0].name),
        voices: paths.models_dir.join(models::PINNED[1].name),
    })
    .into_iter()
    .filter(|v| all || is_english_kokoro(v))
    .collect()
}

/// English voice names from the output of `say -v ?`, in order, deduplicated.
/// Lines look like `Eddy (English (US))  en_US    # Hello!`; odd lines are skipped.
pub fn parse_say_voices(out: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in out.lines() {
        let Some((left, _sample)) = line.split_once('#') else {
            continue;
        };
        let left = left.trim_end();
        let Some(split) = left.rfind(char::is_whitespace) else {
            continue;
        };
        let (name, locale) = (left[..split].trim(), left[split..].trim());
        let is_english = locale
            .strip_prefix("en")
            .is_some_and(|rest| rest.starts_with('_') || rest.starts_with('-'));
        if name.is_empty() || !is_english || names.iter().any(|n| n == name) {
            continue;
        }
        names.push(name.to_string());
    }
    names
}

/// English voices installed on this Mac, or empty if `say` can't be run.
pub fn system_voices() -> Vec<String> {
    let out = Command::new("/usr/bin/say").args(["-v", "?"]).output();
    match out {
        Ok(o) if o.status.success() => parse_say_voices(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// How long a list of system voices is reused. macOS can add voices at any
/// time (System Settings), but asking means running `say`.
const SAY_VOICES_FOR: Duration = Duration::from_secs(10 * 60);

/// Remembers both voice lists between polls.
#[derive(Default)]
pub struct VoiceCache {
    say: Option<(Instant, Vec<String>)>,
    /// Only kept while the model is installed.
    kokoro: Option<Vec<String>>,
}

impl VoiceCache {
    /// System voices, "System Default" first.
    pub fn say(&mut self) -> Vec<String> {
        if let Some((at, voices)) = &self.say {
            if at.elapsed() < SAY_VOICES_FOR {
                return voices.clone();
            }
        }
        let mut voices = vec![SYSTEM_DEFAULT.to_string()];
        voices.extend(say_voices(false));
        self.say = Some((Instant::now(), voices.clone()));
        voices
    }

    /// Kokoro voices; empty until the model is installed.
    pub fn kokoro(&mut self, paths: &Paths, installed: bool) -> Vec<String> {
        if !installed {
            self.kokoro = None;
            return Vec::new();
        }
        self.kokoro
            .get_or_insert_with(|| kokoro_voices(paths, false))
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kokoro_names_are_told_from_system_voices() {
        for v in KOKORO_ENGLISH.iter().chain(&["jf_alpha", "zm_yunxi"]) {
            assert!(is_kokoro_name(v), "{v}");
        }
        for v in [
            "Daniel",
            "none",
            SYSTEM_DEFAULT,
            "af_",
            "Eddy (English (US))",
            "",
        ] {
            assert!(!is_kokoro_name(v), "{v}");
        }
    }

    #[test]
    fn finds_a_voice_in_the_list_by_its_full_name() {
        let out = "Amelie              fr_CA    # Bonjour\nEddy (English (US)) en_US    # Hi\n";
        assert!(listed(out, "Amelie") && listed(out, "Eddy (English (US))"));
        assert!(!listed(out, "Amel") && !listed(out, "Daniel"));
    }
}
