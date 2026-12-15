//! Text -> IPA phonemes by running the system `espeak-ng` as a separate
//! process. (espeak-ng is GPL; running it as a program, never linking it,
//! keeps claudible MIT OR Apache-2.0.)
use super::proc::wait_deadline;
use crate::paths::Paths;
use crate::{ClaudibleError, Result};
use regex::Regex;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

pub trait Phonemizer: Send + Sync {
    fn phonemize(&self, text: &str) -> Result<String>;
}

/// Directories searched after `PATH`: Homebrew on Apple Silicon and Intel.
const EXTRA_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// `espeak-ng` on `PATH`, then in the usual Homebrew directories.
pub fn find_espeak() -> Option<PathBuf> {
    let extra: Vec<&Path> = EXTRA_DIRS.iter().map(Path::new).collect();
    find_espeak_in(std::env::var_os("PATH").as_deref(), &extra)
}

/// Lookup with an explicit `PATH` value and extra directories (testable).
pub fn find_espeak_in(path_var: Option<&OsStr>, extra: &[&Path]) -> Option<PathBuf> {
    let from_path = path_var
        .map(|p| std::env::split_paths(p).collect::<Vec<_>>())
        .unwrap_or_default();
    from_path
        .iter()
        .map(PathBuf::as_path)
        .chain(extra.iter().copied())
        .map(|d| d.join("espeak-ng"))
        .find(|p| p.is_file())
}

/// Punctuation espeak would drop; we keep it, as Kokoro's vocabulary has it.
const MARKS: &str = ";:,.!?\u{a1}\u{bf}\u{2014}\u{2026}\"\u{ab}\u{bb}\u{201c}\u{201d}";

pub struct EspeakCli {
    bin: PathBuf,
    timeout: Duration,
    max_fragment: usize,
    sentinel: Mutex<Sentinel>,
    log: Option<Paths>,
}

/// Learning state for the stress-parity word (see `EspeakCli::learn_sentinel`).
#[derive(Default)]
struct Sentinel {
    ipa: Option<String>,
    attempts: u8,
}

/// A word that always carries primary stress.
const SENTINEL: &str = "dog";
/// Learning the sentinel's phonemes is tried at most this many times.
const SENTINEL_ATTEMPTS: u8 = 3;
/// One espeak-ng call must finish within this long.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest fragment (in chars) sent to espeak-ng in one call.
pub const MAX_FRAGMENT_CHARS: usize = 400;

/// Split a fragment into pieces of at most `max` chars: at whitespace, and
/// only inside a single over-long token, on char boundaries. Whitespace runs
/// collapse to one space. Empty for blank input.
pub fn split_fragment(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0;
    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if wlen > max {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                cur_len = 0;
            }
            let chars: Vec<char> = word.chars().collect();
            out.extend(chars.chunks(max).map(|c| c.iter().collect::<String>()));
            continue;
        }
        if cur_len > 0 && cur_len + 1 + wlen > max {
            out.push(std::mem::take(&mut cur));
            cur_len = 0;
        }
        if cur_len > 0 {
            cur.push(' ');
            cur_len += 1;
        }
        cur.push_str(word);
        cur_len += wlen;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A failed stdin write is an error, except a closed pipe after the child
/// already exited successfully (it simply did not need the rest).
pub fn check_stdin_write(result: std::io::Result<()>, child_succeeded: bool) -> Result<()> {
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe && child_succeeded => Ok(()),
        Err(e) => Err(ClaudibleError::new(
            "Can't send text to espeak-ng",
            e.to_string(),
            "Re-run; if it keeps happening reinstall it with `brew reinstall espeak-ng`",
        )),
    }
}

impl EspeakCli {
    pub fn new(bin: PathBuf) -> Self {
        Self {
            bin,
            timeout: DEFAULT_TIMEOUT,
            max_fragment: MAX_FRAGMENT_CHARS,
            sentinel: Mutex::new(Sentinel::default()),
            log: None,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_max_fragment(mut self, chars: usize) -> Self {
        self.max_fragment = chars;
        self
    }

    pub fn with_log(mut self, paths: Paths) -> Self {
        self.log = Some(paths);
        self
    }

    fn note(&self, msg: &str) {
        if let Some(p) = &self.log {
            crate::log::log(p, msg);
        }
    }

    /// Phonemes of the sentinel word, learned from this very espeak-ng.
    ///
    /// The `dog` prefix trick assumes espeak-ng 1.52.x behaviour, checked
    /// against Python `phonemizer` on 75 fragments: the CLI adds a primary
    /// stress to a clause that has none, a stressed first word in the same
    /// clause prevents that, and the words after it keep the stress the
    /// library API would give them. A newer espeak-ng may change this; the
    /// `token_ids_match_reference_for_corpus` test (needs espeak-ng) is the
    /// check. Only success is cached. A failure is logged and learning is
    /// retried on later fragments, up to `SENTINEL_ATTEMPTS` tries in all.
    fn learn_sentinel(&self) -> Option<String> {
        let mut st = self.sentinel.lock().unwrap_or_else(|p| p.into_inner());
        if st.ipa.is_none() && st.attempts < SENTINEL_ATTEMPTS {
            st.attempts += 1;
            match self.run_raw(SENTINEL) {
                Ok(ipa) if !ipa.is_empty() => st.ipa = Some(ipa),
                other => {
                    let why = other
                        .err()
                        .map_or("empty output".to_string(), |e| e.to_string());
                    self.note(&format!(
                        "espeak-ng sentinel learning failed (attempt {} of {SENTINEL_ATTEMPTS}): {why}",
                        st.attempts
                    ));
                    if st.attempts == SENTINEL_ATTEMPTS {
                        self.note(
                            "espeak-ng stress parity degraded: giving up on the sentinel; stress marks may differ from the reference",
                        );
                    }
                }
            }
        }
        st.ipa.clone()
    }

    /// Phonemes for one mark-free fragment, matching the library API that
    /// Python `phonemizer` calls (`espeak_TextToPhonemes`).
    ///
    /// The CLI differs from that API in one way: when a clause has no primary
    /// stress at all (`the`, `in it`, `not ours`) the CLI adds one (`ðˈə`,
    /// `ɪn ˈɪt`, `nˈɑːt aʊɚz`) while the API leaves it (`ðə`, `ɪn ɪt`,
    /// `nˌɑːt aʊɚz`). Putting a stressed word first in the same clause stops
    /// that promotion without changing the fragment's own stress, so we
    /// phonemize `dog <fragment>` and strip the phonemes of `dog`.
    fn run(&self, fragment: &str) -> Result<String> {
        if let Some(sentinel) = self.learn_sentinel() {
            let with = self.run_raw(&format!("{SENTINEL} {fragment}"))?;
            if let Some(rest) = with.strip_prefix(sentinel.as_str()) {
                if rest.is_empty() || rest.starts_with(' ') {
                    return Ok(rest.trim().to_string());
                }
            }
        }
        self.run_raw(fragment)
    }

    /// One mark-free fragment through `espeak-ng -q -b 1 -v en-us --ipa`,
    /// reading the text on stdin (so text starting with '-' is never parsed
    /// as an option). Stdin is fed from its own thread while stdout and
    /// stderr are drained concurrently, under a deadline.
    fn run_raw(&self, fragment: &str) -> Result<String> {
        let fail = |why: String| {
            ClaudibleError::new(
                "Can't run espeak-ng",
                why,
                "Install it with `brew install espeak-ng`",
            )
        };
        let mut child = Command::new(&self.bin)
            .args(["-q", "-b", "1", "-v", "en-us", "--ipa"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| fail(format!("{}: {e}", self.bin.display())))?;
        let mut data = fragment.as_bytes().to_vec();
        data.push(b'\n');
        let stdin = child.stdin.take();
        let (wtx, wrx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = match stdin {
                Some(mut s) => s.write_all(&data),
                None => Ok(()),
            };
            let _ = wtx.send(r); // stdin drops here: EOF for the child
        });
        let drain = |r: Option<Box<dyn Read + Send>>| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(mut r) = r {
                    let _ = r.read_to_end(&mut buf);
                }
                let _ = tx.send(buf);
            });
            rx
        };
        let orx = drain(child.stdout.take().map(|s| Box::new(s) as _));
        let erx = drain(child.stderr.take().map(|s| Box::new(s) as _));

        let status =
            match wait_deadline(&mut child, self.timeout) {
                Ok(Some(st)) => st,
                Ok(None) => return Err(ClaudibleError::new(
                    "espeak-ng did not answer",
                    format!("it timed out after {:?}", self.timeout),
                    "Try again; if it keeps hanging reinstall it with `brew reinstall espeak-ng`",
                )),
                Err(e) => return Err(fail(e.to_string())),
            };
        let patience = Duration::from_secs(2);
        let write = wrx.recv_timeout(patience).unwrap_or(Ok(()));
        let out = orx.recv_timeout(patience).unwrap_or_default();
        let err = erx.recv_timeout(patience).unwrap_or_default();
        if !status.success() {
            return Err(fail(format!(
                "it exited with {status}: {}",
                String::from_utf8_lossy(&err).trim()
            )));
        }
        check_stdin_write(write, true)?;
        Ok(clean_output(&String::from_utf8_lossy(&out)))
    }
}

/// Join clause lines, drop `(en)`-style language-switch flags and any
/// trailing marks espeak adds itself (we re-attach the originals).
fn clean_output(raw: &str) -> String {
    static FLAGS: OnceLock<Regex> = OnceLock::new();
    let flags = FLAGS.get_or_init(|| Regex::new(r"\([a-z]{2,3}(-[a-z0-9]+)*\)").unwrap());
    let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let no_flags = flags.replace_all(&joined, "");
    let words = no_flags.split_whitespace().collect::<Vec<_>>().join(" ");
    words
        .trim_end_matches(|c| MARKS.contains(c) || c == ' ')
        .to_string()
}

impl Phonemizer for EspeakCli {
    /// Like Python `phonemizer` with `preserve_punctuation=True`: split at
    /// marks, phonemize each fragment, re-attach the marks with one space
    /// where whitespace followed them. A `.` or `,` between digits is part of
    /// the number, not a mark.
    fn phonemize(&self, text: &str) -> Result<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut frag = String::new();
        let mut i = 0;
        let flush = |frag: &mut String, out: &mut String| -> Result<()> {
            let parts: Vec<String> = split_fragment(frag, self.max_fragment)
                .iter()
                .map(|p| self.run(p))
                .collect::<Result<_>>()?;
            out.push_str(&parts.join(" "));
            frag.clear();
            Ok(())
        };
        while i < chars.len() {
            let c = chars[i];
            let in_number = (c == '.' || c == ',')
                && i > 0
                && chars[i - 1].is_ascii_digit()
                && chars.get(i + 1).is_some_and(char::is_ascii_digit);
            if MARKS.contains(c) && !in_number {
                flush(&mut frag, &mut out)?;
                out.push(c);
                let mut spaced = false;
                while chars.get(i + 1).is_some_and(|n| n.is_whitespace()) {
                    spaced = true;
                    i += 1;
                }
                if spaced {
                    out.push(' ');
                }
            } else {
                frag.push(c);
            }
            i += 1;
        }
        flush(&mut frag, &mut out)?;
        Ok(out.trim().to_string())
    }
}
