use std::{collections::HashMap, fs};
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap();
    let vocab: HashMap<String, i64> = j["vocab"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_i64().unwrap())).collect();
    let (mut ok, mut n) = (0, 0);
    for s in j["sentences"].as_array().unwrap() {
        let text = s["text"].as_str().unwrap();
        let raw = phonemize(text);
        let ph: String = raw.chars().filter(|c| vocab.contains_key(&c.to_string())).collect();
        let ph = ph.trim().to_string();
        let ids: Vec<i64> = ph.chars().map(|c| vocab[&c.to_string()]).collect();
        let refids: Vec<i64> = s["ids"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        n += 1;
        let m = ids == refids;
        if m { ok += 1 }
        println!("{} {}\n   got {}\n   ref {}", if m { "MATCH" } else { "DIFF " }, text, ph, s["phonemes"].as_str().unwrap());
    }
    println!("MATCH {ok}/{n}");
}

const MARKS: &str = ";:,.!?\u{a1}\u{bf}\u{2014}\u{2026}\"\u{ab}\u{bb}\u{201c}\u{201d}";

/// Emulates python `phonemizer` preserve_punctuation: split on marks, phonemize
/// each chunk with espeak, re-attach marks with their original trailing whitespace.
fn phonemize(text: &str) -> String {
    let mut out = String::new();
    let mut chunk = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let flush = |chunk: &mut String, out: &mut String| {
        let t = chunk.trim();
        if !t.is_empty() {
            let ph = espeak_rs::text_to_phonemes(t, "en-us", None).unwrap().join(" ");
            // espeak appends its own clause terminator; strip it, the marks are re-added by us
            out.push_str(ph.trim_end_matches(|c| MARKS.contains(c) || c == ' '));
        }
        chunk.clear();
    };
    while i < chars.len() {
        let c = chars[i];
        let in_number = (c == '.' || c == ',')
            && i > 0
            && chars[i - 1].is_ascii_digit()
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit();
        if MARKS.contains(c) && !in_number {
            flush(&mut chunk, &mut out);
            out.push(c);
            let mut had_space = false;
            while i + 1 < chars.len() && chars[i + 1].is_whitespace() {
                had_space = true;
                i += 1;
            }
            if had_space {
                out.push(' ');
            }
        } else {
            chunk.push(c);
        }
        i += 1;
    }
    flush(&mut chunk, &mut out);
    out.trim().to_string()
}
