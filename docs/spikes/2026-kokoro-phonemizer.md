# Spike: Kokoro phonemizer and tray prototype (Task 1)

Date: 2026-12-14. Throwaway code: `spikes/kokoro-phonemize/`, `spikes/tray-proto/` (own Cargo projects, own `[workspace]`).
Host: Apple Silicon (aarch64-apple-darwin), Rust 1.97.1. No audio or screen access, so anything that needs ears or eyes is marked.

## Decision

1. **Phonemizer: statically linked espeak-ng via `espeak-rs` 0.2.0, wrapped in a punctuation-preserving splitter.**
   It reproduces the current Python `kokoro-onnx` token IDs on 20/20 test sentences, so the voice the owner hears today is unchanged.
2. **Inference: `ort` 2.0.0-rc.15 (statically linked ONNX Runtime), working end to end.** 62 tokens produced 4.05 s of audio in about 540 ms warm (RTF about 0.13), on par with Python (about 480 ms).
3. **Menu bar: `tray-icon` 0.28 + `tao` 0.38 is viable** for everything the spec needs on macOS (details below). Two behaviours still need eyes: marked "needs owner confirmation at Task 11".
4. **Fallbacks:** (a) `misaki-rs` (pure Rust G2P, no C, no GPL) behind a `Phonemizer` trait; (b) `say`, which stays default and the runtime fallback for any Kokoro failure (spec 5.4, unchanged).
5. **Scope changes to raise with the owner:** license (espeak-ng is GPL-3.0-or-later), Intel Macs (no prebuilt ONNX Runtime), and the Kokoro session cold start (see Risks).

## Evidence: phonemizers

Reference = Python `kokoro_onnx.tokenizer.Tokenizer` (espeak-ng 1.52 via `phonemizer`, `preserve_punctuation=True`, `with_stress=True`), run in `~/.claude/tts-venv`, the same env `speak.py` uses. Sample set: 20 sentences incl. digits (`3`, `4.5`, `$19.99`, `1,024`, `25%`), abbreviations (`Dr.`, `Mr.`, `a.m.`, `Jan.`, `5th`, `e.g.`, `API`, `HTTP`), code-ish words (`parse_config`, `main.rs`, `--release`, `cargo`, `/users`, `SHA256`). Data: `spikes/kokoro-phonemize/ref/reference.json`, script `ref/gen_ref.py`.

| Candidate | Token-ID match | Release binary (opt-level z, LTO, strip) | aarch64-apple-darwin | x86_64-apple-darwin |
|---|---|---|---|---|
| A. `espeak-rs` (static espeak-ng built from source by cmake) + punctuation wrapper | **20/20** (0/20 without the wrapper, see below) | 705 KB for phonemizer alone; plus espeak data, 0.86 MB minimal English set | builds, ran | not checked, see below |
| B. `misaki-rs` 0.12 (pure Rust, embedded lexicons, no espeak) | 0/20 (different notation, see below) | 15 MB (US+GB lexicons embedded; README says about 10 MB less with US-gold only) | builds, ran | not checked |
| C. Shell out to system `espeak-ng` | not run: `espeak-ng` is not installed here and I did not install it | about 0 (dependency) | n/a | n/a |

Findings per candidate:

- **A.** The raw `espeak_rs::text_to_phonemes` output has identical phonemes but drops punctuation, because Python `phonemizer` keeps marks (`; : , . ! ? ... " quotes`) and the model uses them for prosody. The spike's `phonemize()` in `src/phon_espeak.rs` splits on those marks, phonemizes each chunk, and re-attaches marks with their original trailing space. One more rule was needed: `.`/`,` between two digits (`4.5`, `1,024`, `19.99`) is not a split point. With that, 20/20 IDs match exactly. Requires `cmake` at build time (about 1 min first build). The data dir is located via env var `PIPER_ESPEAKNG_DATA_DIRECTORY`, cwd, or the exe dir; it is **not embedded**. A minimal English-only data dir (`phondata phonindex phontab intonations en_dict lang/gmw/en* `) is 856 KB and still gave 20/20, so it can be embedded with `include_bytes!` and extracted to `~/.local/share/claudible/` on first Kokoro use, or fetched with the model.
- **B.** Misaki is the G2P Kokoro-v1.0 was trained with, so its output may be at least as good, but its notation differs (`A`/`O`/`Y`/`T` for diphthongs and flaps), so IDs cannot match the espeak-based reference, and I cannot judge quality by ear. It also silently drops unknown words without the espeak fallback (`parse_config`'s `config`, `Jan.` came out empty), and its README flags a lexicon-license question (silver/GB data, issue #34). Worth keeping as the pure-Rust fallback, not as the primary.
- **C.** Not measured. It would keep the binary MIT and the GPL out of the process, at the cost of a runtime dependency (`brew install espeak-ng`, or a Homebrew `depends_on`). Needs an owner license decision first (see Risks); equivalent phonemes are expected because it is the same engine, but the CLI IPA flags differ from the library call and would need their own comparison.

## Evidence: inference with `ort` (Step 3)

`spikes/kokoro-phonemize/src/infer.rs`: espeak A phonemizer, tokens padded with 0 at each end, style row `voice[n_tokens-1]` from the `af_heart` array read straight out of `voices-v1.0.bin` (an npz: zip, STORE, `<name>.npy`, float32 `[510,1,256]`, parsed with the `zip` crate plus a 10-line npy header read), speed 1.1. Model inputs: `tokens` int64 `[1,N]`, `style` f32 `[1,256]`, `speed` f32 `[1]`; output `audio` f32 at 24 kHz.

- Text: "Hello, this is a test of the Kokoro voice running from Rust." (62 tokens)
- Runs: 672 ms, 557 ms, 539 ms for 4.05 s of audio (RTF 0.17 -> 0.13). Python on the same box: 1.17 s first, then 0.48 s.
- Phonemize: 46 ms (includes espeak init). Voice file read plus session creation: **3.2 s cold** (with ONNX Runtime's default execution providers, which included CoreML; later measured at 0.74 to 0.91 s with CPU only).
- Output sanity: peak amplitude 0.533, valid 24 kHz mono WAV (`afinfo`). **Not played; needs owner confirmation at Task 11 that it sounds right.** Python's clip is 3.46 s versus 4.05 s here because `kokoro-onnx` trims silence (`kokoro_onnx.trim`); Task 10 must port a trim step, and the `Kokoro.create` loop `phonemes -> split_phonemes (max 510) -> per-batch infer` too.
- Binary: `infer` (ort static + espeak + zip) is 20 MB stripped, 3 system dylibs plus CoreML.framework. `ort` rc.15 downloads its prebuilt ONNX Runtime at build time from cdn.pyke.io.

## Evidence: tray prototype (Step 4)

`spikes/tray-proto/src/main.rs`, 1.4 MB binary. `--selftest` ran for about 3 s (process verified gone afterwards) and exercised, with no panics: tray creation, title swap, check-item moves, removing and re-adding all items of a submenu, changing item text, replacing the whole menu with `set_menu`. Plus `lsappinfo` reported `ApplicationType = UIElement` during the run, i.e. no Dock icon.

| Behaviour | Status | Basis |
|---|---|---|
| Menu-bar-only, no Dock icon | confirmed | `EventLoopExtMacOS::set_activation_policy(Accessory)`; `lsappinfo` showed UIElement while running |
| Icon title swap (🔊 <-> 🔇) | API confirmed, runtime ran; **visual needs owner confirmation at Task 11** | `TrayIcon::set_title(Option<&str>)` (NSStatusItem button title); icon image is optional when a title is set |
| Left click = action, right click = menu | confirmed from source, **click path needs owner confirmation at Task 11** | `with_menu_on_left_click(false)` makes left click emit `TrayIconEvent::Click{button: Left, ..}` while the menu stays on right click (macOS `mouseDown:`/`rightMouseDown:` handlers read `menu_on_left_click` / `menu_on_right_click`). Handle `Up` state to avoid double firing |
| Nested submenus | confirmed | `Submenu` appended to `Menu` (Voice, Speed built; selftest ran) |
| Checkmark items | confirmed | `CheckMenuItem::set_checked`; radio behaviour must be done by hand (uncheck the others) |
| Rebuild items at runtime | confirmed | `Submenu::remove_at` / `append` / `items()` and `TrayIcon::set_menu` worked while the loop was running; also `MenuItem::set_text` |

Notes for Task 11: tray icon must be created on the main thread after `StartCause::Init`; forward tray and menu events into the tao loop via `EventLoopProxy` (`TrayIconEvent::set_event_handler` / `MenuEvent::set_event_handler`, which takes an `Arc` in muda 0.22); use `ControlFlow::WaitUntil` for the config re-poll.

## Model manager pins (Task 9)

Both match the files in `~/.claude/kokoro/`. Official source: the kokoro-onnx project (thewh1teagle/kokoro-onnx), release tag `model-files-v1.0`. URLs verified with HTTP HEAD (redirect to 200, content-length equals local file size).

| File | Bytes | SHA-256 | URL |
|---|---|---|---|
| `kokoro-v1.0.onnx` | 325532387 | `7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5` | https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx |
| `voices-v1.0.bin` | 28214398 | `bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d` | https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin |

Hashes were computed from the local files; I did not re-download to cross-check them against a second copy. If Task 9 also ships the minimal espeak data, pin that too (it will be ours, so hash it at build time).

## Risks and open items

1. **License.** espeak-ng is GPL-3.0-or-later. Statically linking it makes the claudible binary GPL-3 too. Owner decision needed: accept GPL for claudible (fine for Homebrew and crates.io), or use candidate C (separate process, `depends_on "espeak-ng"`), or candidate B. I did not verify this with a lawyer; this is the standard reading.
2. **Intel Macs.** `ort-sys` rc.15's download table has prebuilt ONNX Runtime for `aarch64-apple-darwin` only (no `x86_64-apple-darwin`); the vcpkg path knows x64-osx but nothing is prebuilt. I could not build for x86_64 because only `aarch64-apple-darwin` (and linux-musl) targets are installed and I did not add a rustup target. Options for Task 10: build ONNX Runtime from source for Intel (heavy), use `ort`'s dynamic-load with a user-supplied dylib, or ship Kokoro on Apple Silicon only and keep `say` on Intel. Needs owner call. I also did not check whether Microsoft publishes an x86_64 macOS ONNX Runtime for the current version.
3. **Cold start.** Session creation took 3.2 s, so a short-lived hook process must not load Kokoro per reply. Keep the session in the long-lived menu-bar process (or a small speak daemon) and have the hook just hand off text. *Superseded: with CPU-only inference the cold start is about 0.75 to 0.9 s on one machine (dev/test build, warm file cache), so v0.1 loads the model in the short-lived speaking process on every reply; a warm daemon is future work.*
4. **Quality by ear** (espeak path versus Python, and the misaki fallback) is unverified; owner check at Task 11.
5. espeak-rs-sys builds espeak-ng via cmake, so Homebrew source builds need `depends_on "cmake" => :build`; bottles are unaffected. Cross-arch cmake build for x86_64 is untested.
6. The first Python `kokoro-onnx` call is a lot slower than Rust warm calls only because of session init; per-call speed is equal. No GPU/CoreML EP was tried.
