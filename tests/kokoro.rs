use claudible::config::{Config, EngineKind};
use claudible::engine::kokoro::audio::{write_wav, AfplayPlayer, SAMPLE_RATE};
use claudible::engine::kokoro::phonemize::{find_espeak_in, EspeakCli, Phonemizer};
use claudible::engine::kokoro::tokens::{split_phonemes, tokenize, MAX_TOKENS};
use claudible::engine::kokoro::voices::{list_voices, Styles, VoiceFile};
use claudible::engine::kokoro::{select_engine, select_engine_with, KokoroEngine, Player, Synth};
use claudible::engine::Engine;
use claudible::models::{ModelFiles, PINNED};
use claudible::paths::Paths;
use claudible::{ClaudibleError, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

// ---------- helpers ----------

fn kokoro_cfg() -> Config {
    Config {
        engine: EngineKind::Kokoro,
        ..Config::default()
    }
}

fn log_text(paths: &Paths) -> String {
    std::fs::read_to_string(&paths.log_file).unwrap_or_default()
}

/// Sparse files with the exact pinned sizes: `is_installed` is size-only.
fn fake_installed_models(paths: &Paths) {
    std::fs::create_dir_all(&paths.models_dir).unwrap();
    for f in &PINNED {
        let file = std::fs::File::create(paths.models_dir.join(f.name)).unwrap();
        file.set_len(f.bytes).unwrap();
    }
}

fn fake_espeak(dir: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("espeak-ng");
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn npy(rows: usize) -> Vec<u8> {
    let mut header =
        format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({rows}, 1, 256), }}");
    while (10 + header.len() + 1) % 64 != 0 {
        header.push(' ');
    }
    header.push('\n');
    let mut out = b"\x93NUMPY\x01\x00".to_vec();
    out.extend((header.len() as u16).to_le_bytes());
    out.extend(header.as_bytes());
    for r in 0..rows {
        for _ in 0..256 {
            out.extend((r as f32).to_le_bytes());
        }
    }
    out
}

fn write_npz(path: &Path, voices: &[&str], rows: usize) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for v in voices {
        z.start_file(format!("{v}.npy"), opts).unwrap();
        z.write_all(&npy(rows)).unwrap();
    }
    z.finish().unwrap();
}

type Calls = Arc<Mutex<Vec<String>>>;

struct FakePhon {
    fail_on: Option<&'static str>,
}
impl Phonemizer for FakePhon {
    fn phonemize(&self, text: &str) -> Result<String> {
        if self.fail_on == Some(text) {
            return Err(ClaudibleError::new("phonemizer broke", "fake", "none"));
        }
        if text == "silent" {
            return Ok(String::new());
        }
        Ok("h\u{259}l\u{2c8}o\u{28a}".to_string())
    }
}

struct FakeSynth {
    calls: Arc<Mutex<usize>>,
    fail_on_call: Option<usize>,
}
impl Synth for FakeSynth {
    fn synth(&self, tokens: &[i64], style: &[f32], speed: f32) -> Result<Vec<f32>> {
        assert_eq!(tokens.first(), Some(&0));
        assert_eq!(tokens.last(), Some(&0));
        assert_eq!(style.len(), 256);
        assert!((0.5..=2.0).contains(&speed));
        let mut n = self.calls.lock().unwrap();
        *n += 1;
        if self.fail_on_call == Some(*n) {
            return Err(ClaudibleError::new("ort broke", "fake", "none"));
        }
        Ok(vec![0.1; 240])
    }
}

struct FakePlayer {
    played: Arc<Mutex<usize>>,
    fail_on_play: Option<usize>,
}
impl Player for FakePlayer {
    fn play(&self, samples: &[f32], rate: u32) -> Result<()> {
        assert_eq!(rate, SAMPLE_RATE);
        assert!(!samples.is_empty());
        let mut n = self.played.lock().unwrap();
        *n += 1;
        if self.fail_on_play == Some(*n) {
            return Err(ClaudibleError::new("afplay broke", "fake", "none"));
        }
        Ok(())
    }
}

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

struct Rig {
    engine: KokoroEngine,
    fallback: Calls,
    played: Arc<Mutex<usize>>,
    paths: Paths,
    _dir: TempDir,
}

fn rig(
    phon_fail: Option<&'static str>,
    synth_fail: Option<usize>,
    play_fail: Option<usize>,
) -> Rig {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let fallback: Calls = Arc::default();
    let played = Arc::new(Mutex::new(0));
    let engine = KokoroEngine::with_parts(
        Box::new(FakeSynth {
            calls: Arc::default(),
            fail_on_call: synth_fail,
        }),
        Box::new(FakePhon { fail_on: phon_fail }),
        Box::new(FakePlayer {
            played: played.clone(),
            fail_on_play: play_fail,
        }),
        Box::new(FakeFallback(fallback.clone())),
        "af_heart".into(),
        1.1,
    )
    .with_log(paths.clone());
    Rig {
        engine,
        fallback,
        played,
        paths,
        _dir: dir,
    }
}

fn chunks(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ---------- select_engine ----------

#[test]
fn select_engine_falls_back_to_say_when_model_missing() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let engine = select_engine(&kokoro_cfg(), &paths);
    assert_eq!(engine.name(), "say");
    let log = log_text(&paths);
    assert!(log.contains("not installed"), "log was: {log}");
}

#[test]
fn select_engine_falls_back_to_say_when_espeak_missing() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    fake_installed_models(&paths);
    let engine = select_engine_with(&kokoro_cfg(), &paths, &|| None);
    assert_eq!(engine.name(), "say");
    assert!(log_text(&paths).contains("espeak-ng"));
}

#[test]
fn select_engine_returns_kokoro_when_prereqs_present() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    fake_installed_models(&paths);
    let espeak = fake_espeak(dir.path(), "echo x");
    let engine = select_engine_with(&kokoro_cfg(), &paths, &|| Some(espeak.clone()));
    assert_eq!(engine.name(), "kokoro");
}

#[test]
fn select_engine_returns_say_when_configured_say() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let engine = select_engine(&Config::default(), &paths);
    assert_eq!(engine.name(), "say");
    assert_eq!(log_text(&paths), "");
}

#[test]
fn find_espeak_in_checks_path_then_extra_dirs() {
    let a = TempDir::new().unwrap();
    let b = TempDir::new().unwrap();
    assert!(find_espeak_in(Some(a.path().as_os_str()), &[]).is_none());
    let p = fake_espeak(b.path(), "true");
    assert_eq!(
        find_espeak_in(Some(a.path().as_os_str()), &[b.path()]),
        Some(p.clone())
    );
    assert_eq!(find_espeak_in(Some(b.path().as_os_str()), &[]), Some(p));
}

// ---------- config validation ----------

#[test]
fn speed_is_clamped_to_0_5_through_2_0() {
    let lo = rig(None, None, None);
    assert_eq!(lo.engine.speed(), 1.1);
    let mk = |s: f32| {
        KokoroEngine::with_parts(
            Box::new(FakeSynth {
                calls: Arc::default(),
                fail_on_call: None,
            }),
            Box::new(FakePhon { fail_on: None }),
            Box::new(FakePlayer {
                played: Arc::default(),
                fail_on_play: None,
            }),
            Box::new(FakeFallback(Arc::default())),
            "af_heart".into(),
            s,
        )
        .speed()
    };
    assert_eq!(mk(0.1), 0.5);
    assert_eq!(mk(9.0), 2.0);
    assert_eq!(mk(f32::NAN), 1.0);
    assert_eq!(mk(1.3), 1.3);
}

#[test]
fn unknown_voice_falls_back_to_af_heart_and_logs() {
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let voices = dir.path().join("voices.bin");
    write_npz(&voices, &["af_heart", "bf_emma"], 4);
    let files = ModelFiles {
        model: dir.path().join("m.onnx"),
        voices,
    };
    let mut cfg = kokoro_cfg();
    cfg.kokoro_voice = "no_such_voice".into();
    let e = KokoroEngine::new(
        &cfg,
        &paths,
        &files,
        PathBuf::from("/nonexistent/espeak-ng"),
    );
    assert_eq!(e.voice(), "af_heart");
    assert!(log_text(&paths).contains("no_such_voice"));

    cfg.kokoro_voice = "bf_emma".into();
    let e = KokoroEngine::new(
        &cfg,
        &paths,
        &files,
        PathBuf::from("/nonexistent/espeak-ng"),
    );
    assert_eq!(e.voice(), "bf_emma");
}

// ---------- pipeline and fallback ----------

#[test]
fn happy_path_plays_every_chunk_without_fallback() {
    let r = rig(None, None, None);
    r.engine.speak(&chunks(&["a", "b", "c"])).unwrap();
    assert_eq!(*r.played.lock().unwrap(), 3);
    assert!(r.fallback.lock().unwrap().is_empty());
}

#[test]
fn runtime_failure_mid_reply_falls_back_to_say() {
    let r = rig(None, Some(2), None);
    r.engine
        .speak(&chunks(&["one", "two", "three", "four"]))
        .unwrap();
    assert_eq!(*r.played.lock().unwrap(), 1);
    assert_eq!(*r.fallback.lock().unwrap(), ["two", "three", "four"]);
    assert!(log_text(&r.paths).contains("ort broke"));
}

#[test]
fn phonemizer_failure_falls_back_to_say() {
    let r = rig(Some("boom"), None, None);
    r.engine.speak(&chunks(&["one", "boom", "three"])).unwrap();
    assert_eq!(*r.played.lock().unwrap(), 1);
    assert_eq!(*r.fallback.lock().unwrap(), ["boom", "three"]);
    assert!(log_text(&r.paths).contains("phonemizer broke"));
}

#[test]
fn player_failure_falls_back_to_say() {
    let r = rig(None, None, Some(2));
    r.engine.speak(&chunks(&["one", "two", "three"])).unwrap();
    assert_eq!(*r.fallback.lock().unwrap(), ["two", "three"]);
    assert!(log_text(&r.paths).contains("afplay broke"));
}

#[test]
fn chunk_with_no_speakable_phonemes_is_skipped_not_fatal() {
    let r = rig(None, None, None);
    r.engine
        .speak(&chunks(&["one", "silent", "three"]))
        .unwrap();
    assert_eq!(*r.played.lock().unwrap(), 2);
    assert!(r.fallback.lock().unwrap().is_empty());
}

// ---------- phonemizer wrapper ----------

/// Stand-in CLI. Like the real one it adds a primary stress to a clause that
/// has none ("not ours" -> nˈɑːt) unless a stressed word comes first.
const FAKE_ESPEAK: &str = r#"
in=$(cat)
sent=""
case "$in" in
  "dog") echo "dˈɑːɡ"; exit 0 ;;
  "dog "*) in=${in#dog }; sent="dˈɑːɡ " ;;
esac
case "$in" in
  "Hello") echo "${sent}həlˈoʊ" ;;
  "world") echo "${sent}wˈɜːld" ;;
  "Cost 3.5") echo "${sent}kˈɔst θɹˈiː pˈɔɪnt fˈaɪv" ;;
  "multi"*) printf '%smˈʌlti\nlˈaɪn\n' "$sent" ;;
  "not ours") if [ -n "$sent" ]; then echo "${sent}nˌɑːt aʊɚz"; else echo "nˈɑːt aʊɚz"; fi ;;
  "don't") echo "${sent}dˈoʊnt" ;;
  *) echo "${sent}?" ;;
esac
"#;

#[test]
fn punctuation_wrapper_reattaches_marks() {
    let dir = TempDir::new().unwrap();
    let p = EspeakCli::new(fake_espeak(dir.path(), FAKE_ESPEAK));
    assert_eq!(p.phonemize("Hello, world!").unwrap(), "həlˈoʊ, wˈɜːld!");
    assert_eq!(
        p.phonemize("  Hello ...  world?  ").unwrap(),
        "həlˈoʊ... wˈɜːld?"
    );
    // a decimal point inside a number is not a mark
    assert_eq!(p.phonemize("Cost 3.5").unwrap(), "kˈɔst θɹˈiː pˈɔɪnt fˈaɪv");
    // clause lines from espeak are joined with a space
    assert_eq!(p.phonemize("multi").unwrap(), "mˈʌlti lˈaɪn");
    assert_eq!(p.phonemize("...").unwrap(), "...");
}

#[test]
fn clause_without_primary_stress_is_not_promoted_like_the_cli_does() {
    // Regression: the real CLI turns "not ours" into nˈɑːt aʊɚz; the library
    // API behind the Python reference gives nˌɑːt aʊɚz.
    let dir = TempDir::new().unwrap();
    let p = EspeakCli::new(fake_espeak(dir.path(), FAKE_ESPEAK));
    assert_eq!(
        p.phonemize("don't, not ours.").unwrap(),
        "dˈoʊnt, nˌɑːt aʊɚz."
    );
}

#[test]
fn phonemizer_falls_back_to_plain_run_when_sentinel_prefix_is_lost() {
    let dir = TempDir::new().unwrap();
    // never echoes the sentinel's phonemes
    let p = EspeakCli::new(fake_espeak(
        dir.path(),
        "in=$(cat); case \"$in\" in \"dog\") echo X;; \"dog hi\") echo Y;; *) echo plain;; esac",
    ));
    assert_eq!(p.phonemize("hi").unwrap(), "plain");
}

#[test]
fn phonemizer_reports_missing_binary() {
    let p = EspeakCli::new(PathBuf::from("/nonexistent/espeak-ng"));
    let e = p.phonemize("hi").unwrap_err();
    assert!(e.what.contains("espeak-ng"));
}

#[test]
fn phonemizer_reports_nonzero_exit() {
    let dir = TempDir::new().unwrap();
    let p = EspeakCli::new(fake_espeak(
        dir.path(),
        "cat >/dev/null; echo bad >&2; exit 3",
    ));
    let e = p.phonemize("hi").unwrap_err();
    assert!(e.why.contains("bad"), "{e}");
}

// ---------- tokens ----------

#[test]
fn tokenize_pads_with_zero_and_drops_unknown() {
    // 'h' = 50, 'ə' = 83, '\u{1F600}' and 'Z' are not in the vocab
    let ids = tokenize("h\u{1F600}\u{259}Z");
    assert_eq!(ids, vec![0, 50, 83, 0]);
    assert_eq!(tokenize(""), vec![0, 0]);
}

fn reference() -> serde_json::Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/kokoro/reference.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn ref_ids(s: &serde_json::Value) -> Vec<i64> {
    let mut v = vec![0];
    v.extend(
        s["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap()),
    );
    v.push(0);
    v
}

#[test]
fn tokenize_matches_reference_ids_from_fixture() {
    let r = reference();
    let sentences = r["sentences"].as_array().unwrap();
    assert_eq!(sentences.len(), 20);
    for s in sentences {
        let ph = s["phonemes"].as_str().unwrap();
        assert_eq!(tokenize(ph), ref_ids(s), "phonemes: {ph}");
    }
}

#[test]
fn long_input_is_split_under_510_tokens() {
    let sentence = "həlˈoʊ ðɪs ɪz ɐ tˈɛst. ";
    let long = sentence.repeat(200); // ~ 4400 tokens
    let parts = split_phonemes(&long, MAX_TOKENS);
    assert!(parts.len() > 8);
    for p in &parts {
        let n = tokenize(p).len() - 2;
        assert!((1..=MAX_TOKENS).contains(&n), "piece of {n} tokens");
    }
    // splitting at sentence boundaries: every piece ends a sentence
    for p in &parts {
        assert!(p.trim_end().ends_with('.'), "{p:?}");
    }
    // a single enormous word with no boundary is hard-cut, nothing lost
    let word = "a".repeat(1500);
    let parts = split_phonemes(&word, MAX_TOKENS);
    assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), 1500);
    assert!(parts.iter().all(|p| p.len() <= MAX_TOKENS));
    assert_eq!(split_phonemes("", MAX_TOKENS), Vec::<String>::new());
}

// ---------- voices ----------

#[test]
fn voices_npz_lists_voices_and_style_shapes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("voices.bin");
    write_npz(&path, &["bf_emma", "af_heart"], 3);
    let files = ModelFiles {
        model: dir.path().join("m.onnx"),
        voices: path.clone(),
    };
    assert_eq!(list_voices(&files), vec!["af_heart", "bf_emma"]);

    let vf = VoiceFile::new(path);
    let s1 = vf.style_for("af_heart", 1).unwrap();
    assert_eq!(s1.len(), 256);
    assert!(s1.iter().all(|&x| x == 0.0));
    let s2 = vf.style_for("af_heart", 2).unwrap();
    assert!(s2.iter().all(|&x| x == 1.0));
    // more tokens than rows clamps to the last row
    let s9 = vf.style_for("bf_emma", 400).unwrap();
    assert!(s9.iter().all(|&x| x == 2.0));
    assert!(vf.style_for("nope", 1).is_err());
    // missing file: empty list, error on style
    let none = ModelFiles {
        model: PathBuf::new(),
        voices: dir.path().join("missing.bin"),
    };
    assert!(list_voices(&none).is_empty());
}

// ---------- audio ----------

#[test]
fn wav_writer_roundtrip() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("x.wav");
    let samples: Vec<f32> = (0..2400).map(|i| ((i as f32) * 0.05).sin() * 0.8).collect();
    write_wav(&path, &samples, SAMPLE_RATE).unwrap();
    let mut rd = hound::WavReader::open(&path).unwrap();
    assert_eq!(rd.spec().sample_rate, 24_000);
    assert_eq!(rd.spec().channels, 1);
    assert_eq!(rd.spec().bits_per_sample, 16);
    let back: Vec<f32> = rd
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();
    assert_eq!(back.len(), samples.len());
    for (a, b) in samples.iter().zip(&back) {
        assert!((a - b).abs() <= 1.0 / 32768.0 + 1e-6, "{a} vs {b}");
    }
}

#[test]
fn afplay_player_deletes_its_temp_file() {
    let dir = TempDir::new().unwrap();
    // `true` stands in for afplay: exits 0 and ignores the file argument
    let p = AfplayPlayer::with_program(dir.path().to_path_buf(), "true".into());
    p.play(&[0.1; 100], SAMPLE_RATE).unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    let bad = AfplayPlayer::with_program(dir.path().to_path_buf(), "false".into());
    assert!(bad.play(&[0.1; 100], SAMPLE_RATE).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

// ---------- ignored: need espeak-ng / the real model ----------

#[test]
#[ignore = "needs espeak-ng (brew install espeak-ng)"]
fn token_ids_match_reference_for_corpus() {
    let espeak = claudible::engine::kokoro::phonemize::find_espeak()
        .expect("espeak-ng not found; brew install espeak-ng");
    let p = EspeakCli::new(espeak);
    let r = reference();
    let mut ok = 0;
    for s in r["sentences"].as_array().unwrap() {
        let text = s["text"].as_str().unwrap();
        let got_ph = p.phonemize(text).unwrap();
        let got = tokenize(&got_ph);
        if got == ref_ids(s) {
            ok += 1;
        } else {
            eprintln!(
                "DIFF {text}\n  ref phonemes: {}\n  got phonemes: {got_ph}\n  ref ids: {:?}\n  got ids: {got:?}",
                s["phonemes"].as_str().unwrap(),
                ref_ids(s)
            );
        }
    }
    assert_eq!(ok, 20, "token IDs matched on {ok}/20 sentences");
}

#[test]
#[ignore = "needs the real Kokoro model (CLAUDIBLE_TEST_MODEL_DIR, default ~/.claude/kokoro) and espeak-ng"]
fn synthesizes_nonempty_24khz_audio() {
    use claudible::engine::kokoro::infer::OrtSynth;
    let dir = std::env::var_os("CLAUDIBLE_TEST_MODEL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap()).join(".claude/kokoro"));
    let espeak = claudible::engine::kokoro::phonemize::find_espeak().expect("espeak-ng missing");
    let ph = EspeakCli::new(espeak)
        .phonemize("Hello, this is a test of the Kokoro voice.")
        .unwrap();
    let tokens = tokenize(&ph);
    let style = VoiceFile::new(dir.join("voices-v1.0.bin"))
        .style_for("af_heart", tokens.len() - 2)
        .unwrap();
    let synth = OrtSynth::new(dir.join("kokoro-v1.0.onnx"));
    let t0 = std::time::Instant::now();
    let samples = synth.synth(&tokens, &style, 1.0).unwrap();
    let cold = t0.elapsed();
    let t1 = std::time::Instant::now();
    let warm_samples = synth.synth(&tokens, &style, 1.0).unwrap();
    eprintln!(
        "cold (session load + first run) {cold:?}; warm run {:?}; {} samples ({:.2}s audio)",
        t1.elapsed(),
        warm_samples.len(),
        warm_samples.len() as f32 / SAMPLE_RATE as f32
    );
    assert!(!samples.is_empty());
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.05, "peak {peak}");
    assert!(samples.len() > SAMPLE_RATE as usize / 2);
}
