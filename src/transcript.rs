//! Claude Code transcript (JSONL) parsing (spec 5.8).

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub role: Role,
    pub text: String,
    pub tool_calls: Vec<String>,
}

const TOOL_ARG_MAX: usize = 60;
const ARG_KEYS: [&str; 8] = [
    "file_path",
    "command",
    "pattern",
    "url",
    "description",
    "path",
    "query",
    "prompt",
];

/// One parsed user/assistant transcript entry.
struct Msg {
    role: Role,
    /// Text blocks (thinking and tool blocks excluded), non-empty only.
    texts: Vec<String>,
    tool_calls: Vec<String>,
    /// User message that is a real prompt (string, or has a text block).
    is_prompt: bool,
}

fn collapse(s: &str) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
        if out.chars().count() > TOOL_ARG_MAX {
            break;
        }
    }
    if out.chars().count() > TOOL_ARG_MAX {
        out = out.chars().take(TOOL_ARG_MAX).collect();
    }
    out
}

fn tool_line(block: &Value) -> String {
    let name = block.get("name").and_then(Value::as_str).unwrap_or("tool");
    let input = block.get("input");
    let arg = input.and_then(|i| {
        ARG_KEYS
            .iter()
            .find_map(|k| {
                i.get(*k)
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                i.as_object()?
                    .values()
                    .find_map(|v| v.as_str().filter(|s| !s.trim().is_empty()))
            })
    });
    match arg {
        Some(a) => format!("{name} {}", collapse(a)),
        None => name.to_string(),
    }
}

/// True for user text that is hook/harness noise rather than something the
/// person typed: empty, only `<system-reminder>`/`<command-*>` wrapper blocks,
/// or an interrupt marker.
fn is_noise(text: &str) -> bool {
    let mut rest = text.trim();
    loop {
        if rest.is_empty() || rest.starts_with("[Request interrupted by user") {
            return true;
        }
        let close = if rest.starts_with("<system-reminder>") {
            "</system-reminder>".to_string()
        } else if rest.starts_with("<command-") {
            match rest.find('>') {
                Some(e) => format!("</{}>", &rest[1..e]),
                None => return true,
            }
        } else {
            return false;
        };
        match rest.find(&close) {
            Some(i) => rest = rest[i + close.len()..].trim_start(),
            None => return true,
        }
    }
}

fn parse_line(line: &str) -> Option<Msg> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    if v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let role = match v.get("type").and_then(Value::as_str)? {
        "user" => Role::User,
        "assistant" => Role::Assistant,
        _ => return None,
    };
    let content = v.get("message")?.get("content")?;
    // Meta entries (injected skill/hook text) are never prompts or user turns.
    let meta = role == Role::User && v.get("isMeta").and_then(Value::as_bool) == Some(true);
    let keep = |t: &str| !(role == Role::User && (meta || is_noise(t)));
    let mut msg = Msg {
        role,
        texts: Vec::new(),
        tool_calls: Vec::new(),
        is_prompt: false,
    };
    match content {
        Value::String(s) => {
            if keep(s) {
                msg.is_prompt = role == Role::User;
                msg.texts.push(s.clone());
            }
        }
        Value::Array(blocks) => {
            for b in blocks {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = b.get("text").and_then(Value::as_str) {
                            if keep(t) && !t.trim().is_empty() {
                                msg.is_prompt |= role == Role::User;
                                msg.texts.push(t.to_string());
                            }
                        }
                    }
                    Some("tool_use") if role == Role::Assistant => {
                        msg.tool_calls.push(tool_line(b));
                    }
                    _ => {}
                }
            }
        }
        _ => return None,
    }
    Some(msg)
}

/// Text of the last assistant message of the current turn that contains any
/// text block. Never an answer to an earlier prompt.
pub fn final_answer(jsonl: &str) -> Option<String> {
    let mut last = None;
    for m in jsonl.lines().filter_map(parse_line) {
        if m.is_prompt {
            last = None;
        } else if m.role == Role::Assistant && !m.texts.is_empty() {
            last = Some(m.texts);
        }
    }
    last.map(|t| t.join("\n"))
}

/// All assistant text after the last real user prompt, joined with newlines.
pub fn since_last_prompt(jsonl: &str) -> Option<String> {
    let mut texts: Vec<String> = Vec::new();
    for m in jsonl.lines().filter_map(parse_line) {
        match m.role {
            Role::User if m.is_prompt => texts.clear(),
            Role::Assistant => texts.extend(m.texts),
            Role::User => {}
        }
    }
    if texts.is_empty() {
        None
    } else {
        Some(texts.join("\n"))
    }
}

/// Turns after the first `from_line` lines, plus the new total line count.
pub fn turns_from(jsonl: &str, from_line: usize) -> (Vec<Turn>, usize) {
    let mut total = 0;
    let mut turns = Vec::new();
    for (i, line) in jsonl.lines().enumerate() {
        total = i + 1;
        if i < from_line {
            continue;
        }
        let Some(m) = parse_line(line) else { continue };
        if m.texts.is_empty() && m.tool_calls.is_empty() {
            continue;
        }
        turns.push(Turn {
            role: m.role,
            text: m.texts.join("\n"),
            tool_calls: m.tool_calls,
        });
    }
    (turns, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = include_str!("../tests/fixtures/transcripts/simple.jsonl");
    const TOOLS: &str = include_str!("../tests/fixtures/transcripts/tool_heavy.jsonl");
    const MALFORMED: &str = include_str!("../tests/fixtures/transcripts/malformed.jsonl");

    #[test]
    fn final_answer_is_last_assistant_message_with_text() {
        assert_eq!(final_answer(SIMPLE).as_deref(), Some("All done."));
        let t = format!(
            "{SIMPLE}{}\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"x","name":"Bash","input":{"command":"ls"}}]}}"#
        );
        assert_eq!(final_answer(&t).as_deref(), Some("All done."));
        let multi = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"A"},{"type":"text","text":"B"}]}}"#;
        assert_eq!(final_answer(multi).as_deref(), Some("A\nB"));
    }

    #[test]
    fn tool_result_user_messages_are_not_prompts() {
        // The prompt is "Fix the widget bug."; tool_result messages must not reset.
        assert_eq!(
            since_last_prompt(TOOLS).as_deref(),
            Some("Let me look.\nThe widget bug is fixed.")
        );
    }

    #[test]
    fn since_last_prompt_joins_all_assistant_text_after_it() {
        assert_eq!(
            since_last_prompt(SIMPLE).as_deref(),
            Some("First part.\nSecond part.\nAll done.")
        );
    }

    #[test]
    fn malformed_lines_skipped() {
        assert_eq!(final_answer(MALFORMED).as_deref(), Some("Still here."));
        assert_eq!(
            since_last_prompt(MALFORMED).as_deref(),
            Some("Hi!\nStill here.")
        );
        let (turns, n) = turns_from(MALFORMED, 0);
        assert_eq!(n, MALFORMED.lines().count());
        assert_eq!(turns.len(), 3);
    }

    #[test]
    fn no_assistant_text_returns_none() {
        assert_eq!(final_answer(""), None);
        assert_eq!(since_last_prompt(""), None);
        let only_user = r#"{"type":"user","message":{"role":"user","content":"hi"}}"#;
        assert_eq!(final_answer(only_user), None);
        assert_eq!(since_last_prompt(only_user), None);
        let thinking = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"x"}]}}"#;
        assert_eq!(final_answer(thinking), None);
    }

    #[test]
    fn turns_from_is_incremental() {
        let (all, n) = turns_from(SIMPLE, 0);
        assert_eq!(n, 5);
        assert_eq!(all.len(), 5);
        let (again, n2) = turns_from(SIMPLE, n);
        assert!(again.is_empty());
        assert_eq!(n2, 5);
        let (tail, _) = turns_from(SIMPLE, 3);
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[1].text, "All done.");
        assert_eq!(tail[0].role, Role::Assistant);
        assert_eq!(all[0].role, Role::User);
        assert_eq!(all[0].text, "Please add a greeting function.");
    }

    #[test]
    fn tool_calls_collapse_to_name_and_short_arg() {
        let (turns, _) = turns_from(TOOLS, 0);
        // user prompt, assistant(text+Read), assistant(Bash), assistant(text); results skipped
        assert_eq!(turns.len(), 4);
        assert_eq!(turns[1].tool_calls, vec!["Read /tmp/demo/widget.rs"]);
        assert_eq!(turns[2].tool_calls, vec!["Bash cargo test --quiet"]);
        assert_eq!(turns[2].text, "");
        let long = format!(
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"tool_use","name":"Grep","input":{{"pattern":"{}"}}}}]}}}}"#,
            "x".repeat(200)
        );
        let (t, _) = turns_from(&long, 0);
        assert!(t[0].tool_calls[0].starts_with("Grep xxx"));
        assert!(t[0].tool_calls[0].chars().count() <= 70);
    }

    #[test]
    fn sidechain_entries_ignored() {
        let t = concat!(
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"main"}]}}"#,
            "\n",
            r#"{"type":"assistant","isSidechain":true,"message":{"role":"assistant","content":[{"type":"text","text":"sub"}]}}"#,
            "\n"
        );
        assert_eq!(final_answer(t).as_deref(), Some("main"));
        assert_eq!(turns_from(t, 0).0.len(), 1);
    }

    #[test]
    fn thinking_skipped_and_string_content_assistant() {
        let t = concat!(
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"secret"},{"type":"text","text":"shown"}]}}"#,
            "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":"plain string"}}"#,
            "\n"
        );
        assert_eq!(since_last_prompt(t).as_deref(), Some("shown\nplain string"));
        assert_eq!(final_answer(t).as_deref(), Some("plain string"));
    }

    #[test]
    fn large_transcript_parses_quickly() {
        let mut s = String::new();
        for i in 0..20_000 {
            s.push_str(&format!(
                r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"reply number {i} with some padding text to add bulk bulk bulk bulk bulk bulk bulk bulk bulk bulk"}},{{"type":"tool_use","name":"Read","input":{{"file_path":"/tmp/f{i}"}}}}]}}}}"#
            ));
            s.push('\n');
        }
        assert!(s.len() > 4_000_000);
        let start = std::time::Instant::now();
        assert!(final_answer(&s).unwrap().contains("19999"));
        assert!(since_last_prompt(&s).is_some());
        let (turns, n) = turns_from(&s, 0);
        assert_eq!((turns.len(), n), (20_000, 20_000));
        // Guards against quadratic parsing, which on 20k lines takes far longer.
        // Debug builds on shared CI runners measured 1.8 s, about 2.5x a local
        // Apple Silicon run, so the unoptimised budget is looser.
        let budget = if cfg!(debug_assertions) { 5 } else { 1 };
        assert!(
            start.elapsed() < std::time::Duration::from_secs(budget),
            "took {:?}",
            start.elapsed()
        );
    }

    fn asst(t: &str) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"{t}"}}]}}}}"#
        )
    }

    #[test]
    fn meta_user_entries_do_not_reset_since_last_prompt() {
        let t = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            r#"{"type":"user","message":{"role":"user","content":"go"}}"#,
            asst("one"),
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":[{"type":"text","text":"Expanded skill text"}]}}"#,
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"more meta"}}"#,
            asst("two")
        );
        assert_eq!(since_last_prompt(&t).as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn system_reminder_only_user_entry_is_not_a_prompt() {
        let t = format!(
            "{}\n{}\n{}\n{}\n",
            r#"{"type":"user","message":{"role":"user","content":"go"}}"#,
            asst("one"),
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"<system-reminder>\nnote\n</system-reminder>"},{"type":"text","text":"<command-name>/x</command-name>\n<command-args></command-args>"}]}}"#,
            asst("two")
        );
        assert_eq!(since_last_prompt(&t).as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn interrupted_marker_is_not_a_prompt() {
        let t = format!(
            "{}\n{}\n{}\n{}\n",
            r#"{"type":"user","message":{"role":"user","content":"go"}}"#,
            asst("one"),
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            asst("two")
        );
        assert_eq!(since_last_prompt(&t).as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn whitespace_only_user_message_is_not_a_prompt() {
        let t = format!(
            "{}\n{}\n{}\n{}\n",
            r#"{"type":"user","message":{"role":"user","content":"go"}}"#,
            asst("one"),
            r#"{"type":"user","message":{"role":"user","content":"  \n "}}"#,
            asst("two")
        );
        assert_eq!(since_last_prompt(&t).as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn turns_from_skips_meta_user_entries() {
        let t = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            r#"{"type":"user","message":{"role":"user","content":"go"}}"#,
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"meta"}}"#,
            r#"{"type":"user","message":{"role":"user","content":"<system-reminder>x</system-reminder>"}}"#,
            r#"{"type":"user","message":{"role":"user","content":"[Request interrupted by user]"}}"#,
            asst("one")
        );
        let (turns, n) = turns_from(&t, 0);
        assert_eq!(n, 5);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].text, "go");
        assert_eq!(turns[1].text, "one");
    }

    #[test]
    fn multibyte_tool_arg_truncates_on_char_boundary() {
        let t = format!(
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"tool_use","name":"Bash","input":{{"command":"{}"}}}}]}}}}"#,
            "é".repeat(100)
        );
        let (turns, _) = turns_from(&t, 0);
        assert_eq!(turns[0].tool_calls[0], format!("Bash {}", "é".repeat(60)));
    }
}
