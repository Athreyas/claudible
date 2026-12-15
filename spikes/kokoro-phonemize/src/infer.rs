use std::{collections::HashMap, fs, io::Read, time::Instant};
use ort::{session::Session, value::Tensor};

fn load_voice(path: &str, name: &str) -> Vec<f32> {
    // voices-v1.0.bin is an npz (zip, STORE) of <voice>.npy float32 [510,1,256]
    let mut z = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut f = z.by_name(&format!("{name}.npy")).unwrap();
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).unwrap();
    assert_eq!(&buf[..6], b"\x93NUMPY");
    let hl = u16::from_le_bytes([buf[8], buf[9]]) as usize; // v1.0 header
    buf[10 + hl..].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (model, voices, refjson, out) = (&a[1], &a[2], &a[3], &a[4]);
    let text = a.get(5).cloned().unwrap_or("Hello, this is a test of the Kokoro voice running from Rust.".into());
    let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(refjson).unwrap()).unwrap();
    let vocab: HashMap<String, i64> = j["vocab"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_i64().unwrap())).collect();

    let t0 = Instant::now();
    let ph = phonemize(&text);
    let mut ids: Vec<i64> = vec![0];
    ids.extend(ph.chars().filter_map(|c| vocab.get(&c.to_string()).copied()));
    ids.push(0);
    let n = ids.len() - 2;
    let t_ph = t0.elapsed();

    let t1 = Instant::now();
    let voice = load_voice(voices, "af_heart");
    let style: Vec<f32> = voice[(n - 1) * 256..n * 256].to_vec();
    let mut sess = Session::builder(&ort::environment::init().with_name("claudible").build().unwrap()).unwrap().commit_from_file(model).unwrap();
    let t_load = t1.elapsed();

    for run in 0..3 {
        let t2 = Instant::now();
        let outs = sess
            .run(ort::inputs! {
                "tokens" => Tensor::from_array(([1usize, ids.len()], ids.clone().into_boxed_slice())).unwrap(),
                "style" => Tensor::from_array(([1usize, 256], style.clone().into_boxed_slice())).unwrap(),
                "speed" => Tensor::from_array(([1usize], vec![1.1f32].into_boxed_slice())).unwrap(),
            })
            .unwrap();
        let (_, audio) = outs[0].try_extract_tensor::<f32>().unwrap();
        let dt = t2.elapsed();
        let secs = audio.len() as f32 / 24000.0;
        println!("run {run}: {n} tokens -> {:.2}s audio in {:?} (RTF {:.2})", secs, dt, dt.as_secs_f32() / secs);
        if run == 2 {
            let pcm: Vec<i16> = audio.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
            let mut w = Vec::new();
            let dl = (pcm.len() * 2) as u32;
            w.extend(b"RIFF"); w.extend((36 + dl).to_le_bytes()); w.extend(b"WAVEfmt ");
            w.extend(16u32.to_le_bytes()); w.extend(1u16.to_le_bytes()); w.extend(1u16.to_le_bytes());
            w.extend(24000u32.to_le_bytes()); w.extend(48000u32.to_le_bytes()); w.extend(2u16.to_le_bytes()); w.extend(16u16.to_le_bytes());
            w.extend(b"data"); w.extend(dl.to_le_bytes());
            for s in pcm { w.extend(s.to_le_bytes()); }
            fs::write(out, w).unwrap();
            let peak = audio.iter().fold(0f32, |m, s| m.max(s.abs()));
            println!("peak amplitude {peak:.3}, wrote {out}");
        }
    }
    println!("phonemize {:?}, voice+session load {:?}\nphonemes: {ph}", t_ph, t_load);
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
