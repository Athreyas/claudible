import json, sys
from kokoro_onnx.tokenizer import Tokenizer
from kokoro_onnx.config import DEFAULT_VOCAB
S = [
"Hello, this is a short test of the voice.",
"I have updated the configuration file and restarted the service.",
"There are 3 failing tests and 12 warnings.",
"The build took 4.5 seconds on version 2.0.1.",
"Dr. Smith will meet Mr. Jones at 10:30 a.m. on Jan. 5th.",
"Run cargo build and then check the output of git status.",
"The function parse_config returns a Result of Config or an Error.",
"Code block skipped.",
"I fixed the bug in main.rs, but the CI pipeline still fails on macOS.",
"It costs $19.99 per month, roughly 25% less than last year.",
"Use the --release flag, e.g. cargo run --release, for faster builds.",
"Should I commit these changes now, or wait for your review?",
"The API returned a 404 error for the /users endpoint.",
"Kokoro is a lightweight text-to-speech model with 82 million parameters.",
"Open the settings, choose Engine, and then pick Kokoro from the list.",
"Both HTTP and HTTPS requests are handled by the same async runtime.",
"We saw 1,024 requests, 7 timeouts, and 0 crashes.",
"Please don't forget: it's the user's choice, not ours.",
"The SHA256 hash matches, so the download is verified.",
"Done! Everything looks good, and all 42 tests pass.",
]
tk = Tokenizer()
out=[]
for s in S:
    ph = tk.phonemize(s)
    ids = tk.tokenize(ph)
    out.append({"text":s,"phonemes":ph,"ids":ids})
json.dump({"sentences":out,"vocab":DEFAULT_VOCAB}, open(sys.argv[1],"w"), ensure_ascii=False, indent=1)
for o in out: print(o["phonemes"])
