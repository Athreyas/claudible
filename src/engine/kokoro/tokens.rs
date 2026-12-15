//! Phoneme string -> Kokoro token ids.
use std::collections::HashMap;
use std::sync::OnceLock;

/// Longest phoneme sequence the model accepts (excluding the two pad tokens).
pub const MAX_TOKENS: usize = 510;

fn vocab() -> &'static HashMap<char, i64> {
    static VOCAB: OnceLock<HashMap<char, i64>> = OnceLock::new();
    VOCAB.get_or_init(|| {
        let raw: HashMap<String, i64> =
            serde_json::from_str(include_str!("vocab.json")).unwrap_or_default();
        raw.into_iter()
            .filter_map(|(k, v)| {
                let mut it = k.chars();
                let c = it.next()?;
                it.next().is_none().then_some((c, v))
            })
            .collect()
    })
}

/// Number of vocabulary tokens `phonemes` would produce (no padding).
fn count(phonemes: &str) -> usize {
    phonemes.chars().filter(|c| vocab().contains_key(c)).count()
}

/// Token ids for `phonemes`, padded with 0 at both ends. Characters the
/// vocabulary does not know are dropped.
pub fn tokenize(phonemes: &str) -> Vec<i64> {
    let v = vocab();
    let mut ids = vec![0];
    ids.extend(phonemes.chars().filter_map(|c| v.get(&c).copied()));
    ids.push(0);
    ids
}

/// Split a phoneme string into pieces of at most `max` tokens, preferring
/// sentence ends, then word gaps, and hard-cutting only as a last resort.
/// Pieces are never empty and nothing is lost except surrounding spaces.
pub fn split_phonemes(phonemes: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut pieces: Vec<String> = Vec::new();
    let mut cur = String::new();
    for sentence in split_keep(phonemes, |c| matches!(c, '.' | '!' | '?' | '\u{2026}')) {
        for part in fit(&sentence, max) {
            if count(&cur) + count(&part) > max {
                push_piece(&mut pieces, &mut cur);
            }
            cur.push_str(&part);
        }
    }
    push_piece(&mut pieces, &mut cur);
    pieces
}

fn push_piece(pieces: &mut Vec<String>, cur: &mut String) {
    let t = cur.trim();
    if count(t) > 0 {
        pieces.push(t.to_string());
    }
    cur.clear();
}

/// Break one over-long sentence at spaces, then by hard cuts.
fn fit(s: &str, max: usize) -> Vec<String> {
    if count(s) <= max {
        return vec![s.to_string()];
    }
    let mut out = Vec::new();
    for word in split_keep(s, |c| c == ' ') {
        if count(&word) <= max {
            out.push(word);
            continue;
        }
        let mut cut = String::new();
        for c in word.chars() {
            if count(&cut) + usize::from(vocab().contains_key(&c)) > max {
                out.push(std::mem::take(&mut cut));
            }
            cut.push(c);
        }
        out.push(cut);
    }
    // Merge small words back up to `max` so pieces stay few.
    let mut merged: Vec<String> = Vec::new();
    for w in out {
        match merged.last_mut() {
            Some(last) if count(last) + count(&w) <= max => last.push_str(&w),
            _ => merged.push(w),
        }
    }
    merged
}

/// Split after every char matching `is_end` (and the whitespace that follows).
fn split_keep(s: &str, is_end: impl Fn(char) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut ended = false;
    for c in s.chars() {
        if ended && !c.is_whitespace() {
            out.push(std::mem::take(&mut cur));
            ended = false;
        }
        cur.push(c);
        if is_end(c) {
            ended = true;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
