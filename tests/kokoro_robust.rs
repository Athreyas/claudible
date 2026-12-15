//! Timeouts, pipe safety, panic safety, private temp audio, sentinel retry.
use claudible::engine::kokoro::audio::{AfplayPlayer, SAMPLE_RATE};
use claudible::engine::kokoro::phonemize::{split_fragment, EspeakCli, Phonemizer};
use claudible::engine::kokoro::{KokoroEngine, Player, Synth};
use claudible::engine::Engine;
use claudible::paths::Paths;
use claudible::Result;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn log_text(paths: &Paths) -> String {
    std::fs::read_to_string(&paths.log_file).unwrap_or_default()
}

type Calls = Arc<Mutex<Vec<String>>>;

struct FakeFallback(Calls);
impl Engine for FakeFallback {
    fn speak(&self, chunks: &[String]) -> Result<()> {
        self.0.lock().unwrap().extend(chunks.iter().cloned());
        Ok(())
    }
    fn name(&self) -> &'static str {
        "fake-say"
    }
}

struct OkPhon;
impl Phonemizer for OkPhon {
    fn phonemize(&self, _t: &str) -> Result<String> {
        Ok("h\u{259}l\u{2c8}o\u{28a}".into())
    }
}

/// Synth that panics on its Nth call.
struct PanicSynth(Mutex<usize>, usize);
impl Synth for PanicSynth {
    fn synth(&self, _t: &[i64], _s: &[f32], _sp: f32) -> Result<Vec<f32>> {
        let n = {
            let mut g = self.0.lock().unwrap();
            *g += 1;
            *g
        };
        if n == self.1 {
            panic!("synth exploded");
        }
        Ok(vec![0.1; 240])
    }
}

struct OkSynth;
impl Synth for OkSynth {
    fn synth(&self, _t: &[i64], _s: &[f32], _sp: f32) -> Result<Vec<f32>> {
        Ok(vec![0.1; 240])
    }
}

/// Player that panics on its Nth call.
struct PanicPlayer(Mutex<usize>, usize);
impl Player for PanicPlayer {
    fn play(&self, _s: &[f32], _r: u32) -> Result<()> {
        let n = {
            let mut g = self.0.lock().unwrap();
            *g += 1;
            *g
        };
        if n == self.1 {
            panic!("player exploded");
        }
        Ok(())
    }
}

struct NopPlayer;
impl Player for NopPlayer {
    fn play(&self, _s: &[f32], _r: u32) -> Result<()> {
        Ok(())
    }
}

fn chunks(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn engine(
    synth: Box<dyn Synth>,
    phon: Box<dyn Phonemizer>,
    player: Box<dyn Player>,
) -> (KokoroEngine, Calls) {
    let fb: Calls = Arc::default();
    let e = KokoroEngine::with_parts(
        synth,
        phon,
        player,
        Box::new(FakeFallback(fb.clone())),
        "af_heart".into(),
        1.0,
    );
    (e, fb)
}

// ---- 1. timeouts ----

#[test]
fn espeak_hang_times_out_and_falls_back_to_say() {
    let dir = TempDir::new().unwrap();
    let bin = script(dir.path(), "espeak-ng", "exec sleep 30");
    let phon = EspeakCli::new(bin).with_timeout(Duration::from_millis(300));
    let (e, fb) = engine(Box::new(OkSynth), Box::new(phon), Box::new(NopPlayer));
    let t = Instant::now();
    e.speak(&chunks(&["one", "two"])).unwrap();
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    assert_eq!(*fb.lock().unwrap(), ["one", "two"]);
}

#[test]
fn espeak_timeout_error_says_what_why_fix() {
    let dir = TempDir::new().unwrap();
    let bin = script(dir.path(), "espeak-ng", "exec sleep 30");
    let p = EspeakCli::new(bin).with_timeout(Duration::from_millis(200));
    let e = p.phonemize("hi").unwrap_err();
    assert!(e.why.contains("timed out"), "{e}");
}

#[test]
fn afplay_hang_times_out_and_falls_back() {
    let dir = TempDir::new().unwrap();
    let prog = script(dir.path(), "fakeplay", "exec sleep 30");
    let player = AfplayPlayer::with_program(dir.path().join("audio"), prog.display().to_string())
        .with_grace(Duration::from_millis(300));
    let (e, fb) = engine(Box::new(OkSynth), Box::new(OkPhon), Box::new(player));
    let t = Instant::now();
    e.speak(&chunks(&["one", "two"])).unwrap();
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    assert_eq!(*fb.lock().unwrap(), ["one", "two"]);
    // the temp wav was cleaned up
    let left = std::fs::read_dir(dir.path().join("audio")).unwrap().count();
    assert_eq!(left, 0);
}

// ---- 2. stdin / stdout pipe safety ----

#[test]
fn large_fragment_does_not_deadlock() {
    let dir = TempDir::new().unwrap();
    // echoes the whole input; with `dog` prefix handling the sentinel is "dog"
    let bin = script(dir.path(), "espeak-ng", "cat");
    let p = EspeakCli::new(bin)
        .with_timeout(Duration::from_secs(5))
        .with_max_fragment(usize::MAX);
    let text = "word ".repeat(60_000); // 300 KB, no punctuation
    let t = Instant::now();
    let out = p.phonemize(&text).unwrap();
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(out.split_whitespace().count(), 60_000);
}

#[test]
fn fragment_splitter_caps_length_on_whitespace_and_char_boundaries() {
    let text = "alpha beta gamma delta";
    let parts = split_fragment(text, 11);
    assert_eq!(parts, ["alpha beta", "gamma delta"]);
    assert!(split_fragment("short", 400) == ["short"]);
    assert!(split_fragment("   ", 400).is_empty());
    // one huge token with multi-byte chars is cut on char boundaries
    let long = "\u{e9}\u{4e2d}x".repeat(500); // 1500 chars
    let parts = split_fragment(&long, 400);
    assert!(parts.len() >= 4);
    assert!(parts.iter().all(|p| p.chars().count() <= 400));
    assert_eq!(parts.concat(), long);
    // words are never cut when they fit
    let words = "ab ".repeat(300);
    for p in split_fragment(&words, 400) {
        assert!(p.chars().count() <= 400);
        assert!(p.split(' ').all(|w| w == "ab"), "{p:?}");
    }
}

// ---- 3. panic safety ----

#[test]
fn worker_panic_falls_back_to_say_for_remaining_chunks() {
    let (e, fb) = engine(
        Box::new(PanicSynth(Mutex::new(0), 2)),
        Box::new(OkPhon),
        Box::new(NopPlayer),
    );
    e.speak(&chunks(&["a", "b", "c", "d"])).unwrap();
    assert_eq!(*fb.lock().unwrap(), ["b", "c", "d"]);
}

#[test]
fn player_panic_falls_back_to_say() {
    let (e, fb) = engine(
        Box::new(OkSynth),
        Box::new(OkPhon),
        Box::new(PanicPlayer(Mutex::new(0), 2)),
    );
    e.speak(&chunks(&["a", "b", "c"])).unwrap();
    assert_eq!(*fb.lock().unwrap(), ["b", "c"]);
}

// ---- 4. temp audio hygiene ----

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn temp_wav_dir_is_0700_and_file_is_0600() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("mode.txt");
    let prog = script(
        dir.path(),
        "fakeplay",
        &format!("stat -f %Lp \"$1\" > {}", out.display()),
    );
    let audio = dir.path().join("audio");
    let p = AfplayPlayer::with_program(audio.clone(), prog.display().to_string());
    p.play(&[0.1; 100], SAMPLE_RATE).unwrap();
    assert_eq!(mode(&audio), 0o700);
    assert_eq!(std::fs::read_to_string(out).unwrap().trim(), "600");
}

#[test]
fn temp_wav_name_collision_is_not_overwritten() {
    let dir = TempDir::new().unwrap();
    let audio = dir.path().join("audio");
    std::fs::create_dir_all(&audio).unwrap();
    let victim = audio.join("kokoro-fixed-a.wav");
    std::fs::write(&victim, "KEEP").unwrap();
    let names = Mutex::new(vec!["kokoro-fixed-b.wav", "kokoro-fixed-a.wav"]);
    let p =
        AfplayPlayer::with_program(audio.clone(), "true".into()).with_namer(Box::new(move || {
            names.lock().unwrap().pop().unwrap().to_string()
        }));
    p.play(&[0.1; 100], SAMPLE_RATE).unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "KEEP");
    let left: Vec<_> = std::fs::read_dir(&audio).unwrap().flatten().collect();
    assert_eq!(left.len(), 1); // only the pre-existing file; ours was removed
}

// ---- 5. sentinel retry ----

/// Counts calls in `count`; fails the `dog`-only learning call until it has
/// been made `ok_from` times, then behaves like a stress-preserving CLI.
fn counting_cli(dir: &Path, ok_from: usize) -> PathBuf {
    let count = dir.join("count");
    script(
        dir,
        "espeak-ng",
        &format!(
            r#"in=$(cat)
if [ "$in" = "dog" ]; then
  echo dog >> {c}
  n=$(wc -l < {c})
  if [ "$n" -lt {ok} ]; then echo boom >&2; exit 1; fi
  echo "dˈɑːɡ"; exit 0
fi
case "$in" in
  "dog "*) echo "dˈɑːɡ nˌɑːt" ;;
  *) echo "nˈɑːt" ;;
esac"#,
            c = count.display(),
            ok = ok_from
        ),
    )
}

fn learn_calls(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("count"))
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

#[test]
fn sentinel_failure_is_retried_and_later_succeeds() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let p = EspeakCli::new(counting_cli(dir.path(), 2)).with_log(paths.clone());
    // first fragment: learning fails, plain run (promoted stress)
    assert_eq!(p.phonemize("not").unwrap(), "nˈɑːt");
    assert!(log_text(&paths).contains("sentinel"));
    // second: learning retried and succeeds, prefix trick active
    assert_eq!(p.phonemize("not").unwrap(), "nˌɑːt");
    assert_eq!(p.phonemize("not").unwrap(), "nˌɑːt");
    assert_eq!(learn_calls(dir.path()), 2); // no more learning once learned
}

#[test]
fn sentinel_gives_up_after_three_attempts_and_logs() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let p = EspeakCli::new(counting_cli(dir.path(), 999)).with_log(paths.clone());
    for _ in 0..6 {
        assert_eq!(p.phonemize("not").unwrap(), "nˈɑːt");
    }
    assert_eq!(learn_calls(dir.path()), 3);
    let log = log_text(&paths);
    assert!(log.contains("degraded"), "{log}");
    assert_eq!(log.matches("degraded").count(), 1);
}

#[test]
fn stdin_write_error_is_reported() {
    use claudible::engine::kokoro::phonemize::check_stdin_write;
    use std::io::{Error, ErrorKind};
    let other = || Err(Error::other("disk on fire"));
    let e = check_stdin_write(other(), true).unwrap_err();
    assert!(e.why.contains("disk on fire"));
    // closed pipe: an error unless the child already succeeded
    let pipe = || Err(Error::new(ErrorKind::BrokenPipe, "pipe"));
    assert!(check_stdin_write(pipe(), false).is_err());
    assert!(check_stdin_write(pipe(), true).is_ok());
    assert!(check_stdin_write(Ok(()), false).is_ok());
}
