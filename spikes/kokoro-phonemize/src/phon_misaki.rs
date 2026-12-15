use std::{collections::HashMap, fs};
use misaki_rs::{G2P, Language};
fn main() {
    let p = std::env::args().nth(1).unwrap();
    let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap();
    let vocab: HashMap<String, i64> = j["vocab"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_i64().unwrap())).collect();
    let g = G2P::new(Language::EnglishUS);
    let (mut ok, mut n) = (0, 0);
    for s in j["sentences"].as_array().unwrap() {
        let text = s["text"].as_str().unwrap();
        let (raw, _) = g.g2p(text).unwrap();
        let ph: String = raw.chars().filter(|c| vocab.contains_key(&c.to_string())).collect();
        let ids: Vec<i64> = ph.chars().map(|c| vocab[&c.to_string()]).collect();
        let refids: Vec<i64> = s["ids"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        n += 1;
        let m = ids == refids;
        if m { ok += 1 }
        println!("{} {}\n   got {}\n   ref {}", if m { "MATCH" } else { "DIFF " }, text, ph, s["phonemes"].as_str().unwrap());
    }
    println!("MATCH {ok}/{n}");
}
