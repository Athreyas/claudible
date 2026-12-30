//! Text cleaning, sentence chunking and read modes (spec 5.3).

use regex::Regex;
use std::sync::OnceLock;

const CODE_CUE: &str = "Code block skipped.";

struct Patterns {
    code_span: Regex,
    md_link: Regex,
    url: Regex,
    space_before_punct: Regex,
    heading: Regex,
    bullet: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        code_span: Regex::new(r"`([^`\n]*)`").unwrap(),
        md_link: Regex::new(r"!?\[([^\]]*)\]\([^)\s]*\)").unwrap(),
        url: Regex::new(r"https?://\S*[^\s.,;:!?)\]]").unwrap(),
        space_before_punct: Regex::new(r"\s+([.,;:!?])").unwrap(),
        heading: Regex::new(r"^#{1,6}\s+(.*)$").unwrap(),
        bullet: Regex::new(r"^(?:[-*+]|\d+[.)])\s+(.*)$").unwrap(),
    })
}

/// An opening fence: (marker char, marker count). Needs three or more of the
/// same marker; a backtick fence's info string cannot contain a backtick, so
/// "```x``` text" is an inline code span, not a fence.
fn fence_open(trimmed: &str) -> Option<(char, usize)> {
    let marker = match trimmed.chars().next()? {
        c @ ('`' | '~') => c,
        _ => return None,
    };
    let count = trimmed.chars().take_while(|&c| c == marker).count();
    if count < 3 {
        return None;
    }
    if marker == '`' && trimmed[count..].contains('`') {
        return None;
    }
    Some((marker, count))
}

/// A closing fence: only markers of the opening kind, at least as many.
fn fence_closes(trimmed: &str, (marker, count): (char, usize)) -> bool {
    trimmed.chars().count() >= count && trimmed.chars().all(|c| c == marker)
}

fn is_list_marker(trimmed: &str) -> bool {
    patterns().bullet.is_match(trimmed)
}

/// Whether a token with a slash is a file path rather than words such as
/// "read/write": it is rooted, has several slashes, or ends like a file.
fn is_path(tok: &str) -> bool {
    let t = tok
        .trim_start_matches(['(', '[', '"', '\'', '*', '_'])
        .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '*']);
    let last = t.rsplit('/').next().unwrap_or("");
    t.starts_with(['/', '~', '.'])
        || t.ends_with('/')
        || t.matches('/').count() > 1
        || last.contains(['.', ':'])
}

/// Inline transforms: code spans, links, URLs, paths, emphasis characters.
fn clean_inline(line: &str) -> String {
    let p = patterns();
    let s = p.code_span.replace_all(line, |c: &regex::Captures| {
        let inner = &c[1];
        if !inner.is_empty() && inner.chars().all(|ch| ch.is_ascii_alphabetic()) {
            inner.to_string()
        } else {
            String::new()
        }
    });
    let s = p.md_link.replace_all(&s, "$1");
    let s = p.url.replace_all(&s, "link");
    // Drop path-like tokens, keeping trailing sentence punctuation.
    let words: Vec<String> = s
        .split_whitespace()
        .map(|tok| {
            if tok.contains('/') && !is_path(tok) {
                // Ordinary words: read/write, CI/CD, 24/7.
                tok.replace('/', " ")
            } else if tok.contains('/') {
                let trail: String = tok
                    .chars()
                    .rev()
                    .take_while(|c| matches!(c, '.' | ',' | ';' | ':' | '!' | '?'))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                trail
            } else {
                tok.to_string()
            }
        })
        .collect();
    let s = words.join(" ");
    // Strip emphasis characters; an underscore inside a word becomes a space.
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '*' | '>' | '~' | '`' | '|' => {}
            '_' => {
                let inside = i > 0
                    && i + 1 < chars.len()
                    && chars[i - 1].is_alphanumeric()
                    && chars[i + 1].is_alphanumeric();
                if inside {
                    out.push(' ');
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn ensure_period(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() || t.ends_with(['.', '!', '?', ':']) {
        t.to_string()
    } else {
        format!("{t}.")
    }
}

/// Turn a Claude Code reply (markdown) into plain speakable prose.
pub fn clean(text: &str, code_notice: bool) -> String {
    let p = patterns();
    let mut lines: Vec<String> = Vec::new();
    let mut fence: Option<(char, usize)> = None;

    for raw in text.lines() {
        let trimmed = raw.trim();
        if let Some(open) = fence {
            if fence_closes(trimmed, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = fence_open(trimmed) {
            fence = Some(open);
            if code_notice {
                lines.push(CODE_CUE.to_string());
            }
            continue;
        }
        if (raw.starts_with("    ") || raw.starts_with('\t')) && !is_list_marker(trimmed) {
            continue;
        }
        if trimmed.starts_with("$ ") || trimmed == "$" {
            continue;
        }
        if trimmed.len() > 1 && trimmed.starts_with('|') && trimmed.ends_with('|') {
            continue;
        }
        if let Some(c) = p.heading.captures(trimmed) {
            let l = ensure_period(&clean_inline(&c[1]));
            if !l.is_empty() {
                lines.push(l);
            }
        } else if let Some(c) = p.bullet.captures(trimmed) {
            let l = ensure_period(&clean_inline(&c[1]));
            if !l.is_empty() {
                lines.push(l);
            }
        } else {
            lines.push(clean_inline(trimmed));
        }
    }

    let joined = lines.join(" ");
    let collapsed = joined.split_whitespace().collect::<Vec<_>>().join(" ");
    p.space_before_punct
        .replace_all(&collapsed, "$1")
        .into_owned()
}

fn split_sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        let boundary = matches!(c, '.' | '!' | '?' | ':')
            && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        if boundary {
            let t = cur.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
            cur.clear();
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        out.push(t.to_string());
    }
    out
}

/// Group sentences into chunks of at most `max` characters; an oversized
/// sentence stays whole as its own chunk.
pub fn chunk(text: &str, max: usize) -> Vec<String> {
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    for s in split_sentences(text) {
        let len = s.chars().count();
        if cur.is_empty() {
            cur = s;
            cur_len = len;
        } else if cur_len + 1 + len <= max {
            cur.push(' ');
            cur.push_str(&s);
            cur_len += 1 + len;
        } else {
            chunks.push(std::mem::replace(&mut cur, s));
            cur_len = len;
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

/// The first `n` sentences of an already cleaned reply. The code cue is not
/// one of them, and is left out at the end, where nothing follows it.
pub fn summary(cleaned: &str, n: u8) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut left = n.max(1);
    for s in split_sentences(cleaned) {
        if s != CODE_CUE {
            if left == 0 {
                break;
            }
            left -= 1;
        }
        out.push(s);
    }
    while out.len() > 1 && out.last().is_some_and(|s| s == CODE_CUE) {
        out.pop();
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_never_speaks_code_and_keeps_what_follows_it() {
        let t = "I fixed the bug.\n\n```rust\nlet x = secret(1);\n```\n\nAll tests pass now. Ship it. Bye.";
        assert_eq!(
            summary(&clean(t, true), 3),
            "I fixed the bug. Code block skipped. All tests pass now. Ship it."
        );
        assert_eq!(summary(&clean(t, true), 1), "I fixed the bug.");
        let table = "Results are in.\n| a | b |\n|---|---|\nRun this.\n$ rm -rf build\nDone.";
        assert_eq!(
            summary(&clean(table, true), 5),
            "Results are in. Run this. Done."
        );
        assert_eq!(summary("One. Two.", 0), "One.");
    }

    #[test]
    fn words_joined_by_a_slash_are_read() {
        assert_eq!(
            clean("It has read/write access and/or CI/CD, 24/7.", true),
            "It has read write access and or CI CD, 24 7."
        );
        for path in [
            "src/lib.rs",
            "a/b/c",
            "/etc",
            "~/x",
            "./run",
            "docs/",
            "src/a:12",
        ] {
            assert_eq!(clean(&format!("See {path} now"), true), "See now", "{path}");
        }
    }

    #[test]
    fn fenced_block_becomes_cue() {
        let t = "A\n```\nx=1\n```\nB";
        let on = clean(t, true);
        assert!(on.contains("Code block skipped."));
        assert!(!on.contains("x=1"));
        let off = clean(t, false);
        assert!(!off.contains("Code block skipped."));
        assert!(!off.contains("x=1"));
        assert!(off.contains('A') && off.contains('B'));
    }

    #[test]
    fn tilde_fence_dropped() {
        let out = clean("A\n~~~sh\nrm thing\n~~~\nB", false);
        assert!(!out.contains("rm thing"));
        assert!(!out.contains('~'));
    }

    #[test]
    fn unterminated_fence_swallows_rest() {
        let out = clean("Hi.\n```\nsecret code\nmore", true);
        assert!(!out.contains("secret code"));
        assert!(out.contains("Hi."));
    }

    #[test]
    fn four_backtick_fence_with_inner_triple_backticks() {
        let t = "Intro.\n````md\n```rust\nfn main() {}\n```\nstill code\n````\nOutro.";
        let out = clean(t, true);
        assert!(!out.contains("still code"), "{out}");
        assert!(!out.contains("main"), "{out}");
        assert!(out.contains("Intro.") && out.contains("Outro."), "{out}");
    }

    #[test]
    fn single_line_triple_backtick_span_does_not_swallow_rest() {
        let out = clean("```x``` now.\nSecond line.\nThird line.", true);
        assert!(out.contains("Second line."), "{out}");
        assert!(out.contains("Third line."), "{out}");
        assert!(!out.contains("Code block skipped."), "{out}");
    }

    #[test]
    fn unterminated_fence_still_swallows_to_end() {
        let out = clean("Hi.\n```rust\nsecret\n```not a close\nmore secret", true);
        assert!(!out.contains("secret"), "{out}");
        assert!(out.contains("Hi."));
    }

    #[test]
    fn tilde_fence_unaffected() {
        let out = clean("A\n~~~sh\n```\nrm thing\n~~~\nB", false);
        assert!(!out.contains("rm thing"), "{out}");
        assert_eq!(out, "A B");
    }

    #[test]
    fn inline_command_dropped() {
        let out = clean("Run `ssh -o BatchMode=yes mtools` now.", true);
        assert!(!out.contains("ssh"));
        assert!(!out.contains('`'));
        assert!(out.contains("Run") && out.contains("now."));
    }

    #[test]
    fn lone_word_in_backticks_kept() {
        assert_eq!(clean("Say `mute` please.", true), "Say mute please.");
    }

    #[test]
    fn file_paths_dropped() {
        let out = clean(
            "See scripts/zscm_cloud.py:42 and ~/.claude/speak.py, also ./x and /etc/hosts.",
            true,
        );
        assert!(!out.contains('/'));
        assert!(!out.contains("zscm"));
        assert!(!out.contains("speak"));
        assert!(out.starts_with("See"));
    }

    #[test]
    fn url_becomes_link() {
        assert_eq!(
            clean("Go to https://example.com/a/b?c=d now.", true),
            "Go to link now."
        );
    }

    #[test]
    fn markdown_link_keeps_text() {
        assert_eq!(
            clean("Read [the guide](https://example.com/g) first.", true),
            "Read the guide first."
        );
    }

    #[test]
    fn table_rows_dropped() {
        let out = clean("Before.\n| a | b |\n|---|---|\n| 1 | 2 |\nAfter.", true);
        assert!(!out.contains('|'));
        assert!(!out.contains('1'));
        assert_eq!(out, "Before. After.");
    }

    #[test]
    fn heading_becomes_sentence() {
        let out = clean("## Next steps\nDo it.", true);
        assert_eq!(out, "Next steps. Do it.");
    }

    #[test]
    fn bullets_lose_markers() {
        let out = clean("- one\n* two\n1. three", true);
        assert!(!out.contains('-') && !out.contains('*') && !out.contains("1."));
        assert!(out.contains("one") && out.contains("two") && out.contains("three"));
    }

    #[test]
    fn emphasis_stripped() {
        assert_eq!(
            clean("A **bold** and _it_ ~~x~~ > q", true),
            "A bold and it x q"
        );
    }

    #[test]
    fn dollar_prompt_line_dropped() {
        let out = clean("Try:\n$ ls -la\nDone.", true);
        assert!(!out.contains("ls"));
        assert!(out.contains("Done."));
    }

    #[test]
    fn indented_code_dropped() {
        let out = clean("Text.\n\n    let x = 1;\n\tmore code\nEnd.", true);
        assert!(!out.contains("let x"));
        assert!(!out.contains("more code"));
        assert_eq!(out, "Text. End.");
    }

    #[test]
    fn indented_list_item_kept() {
        let out = clean("- a\n    - nested", true);
        assert!(out.contains("nested"));
    }

    #[test]
    fn only_code_yields_cue_or_empty() {
        let out = clean("```\nx\n```", true);
        assert!(out.is_empty() || out == "Code block skipped.");
        assert_eq!(clean("```\nx\n```", false), "");
        assert_eq!(clean("", true), "");
    }

    #[test]
    fn emoji_and_non_ascii_survive() {
        let out = clean("Café 🎉 日本語 ✅.", true);
        assert_eq!(out, "Café 🎉 日本語 ✅.");
    }

    #[test]
    fn chunks_stay_under_250_unless_one_sentence_longer() {
        let sentence = "This is a sentence of moderate length for testing. ";
        let text = sentence.repeat(20);
        let chunks = chunk(&text, 250);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.chars().count() <= 250));
        let long = format!("{} end.", "word ".repeat(100));
        let c2 = chunk(&format!("Short one. {long}"), 250);
        assert_eq!(c2.len(), 2);
        assert_eq!(c2[0], "Short one.");
        assert!(c2[1].chars().count() > 250);
        assert!(chunk("", 250).is_empty());
        assert!(chunk("   ", 250).is_empty());
    }

    #[test]
    fn chunk_counts_chars_not_bytes() {
        let s = "é".repeat(100);
        let text = format!("{s}. {s}.");
        // 102 chars each; both fit in 250 together? 102+1+102=205 -> one chunk.
        assert_eq!(chunk(&text, 250).len(), 1);
        assert_eq!(chunk(&text, 150).len(), 2);
    }

    #[test]
    fn summary_returns_first_three_sentences() {
        let t = "One. Two! Three? Four. Five.";
        assert_eq!(summary(t, 3), "One. Two! Three?");
        assert_eq!(summary("Only one.", 3), "Only one.");
    }
}
