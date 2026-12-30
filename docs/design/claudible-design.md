# claudible — design

> Written while the app was called Claudible. It's now Sezit.

Status: approved by owner with changes (2026-12-14) · macOS first

## 1. Intent and why

Claude Code can already take voice *input*, but it has no way to speak its
*replies*. You dictate, then you read. **claudible** closes that gap: it reads
Claude Code's replies aloud, skips the parts that make no sense spoken (code,
commands, paths, tables), and sits in the menu bar so you can mute it, stop it,
or tune it with one click.

It began as four loose personal pieces: a Python hook script (`speak.py`), the
Kokoro text-to-speech model files, hand-edited hooks in `~/.claude/settings.json`,
and a small Swift menu-bar app. The goal is to make it one thing anyone can
install with one command and have working in a minute.

It is a public, open-source project. Name: **claudible** (Claude + audible).

> Pitch (README, crates.io, brew desc): *Claude Code can listen to you but
> can't talk back. claudible gives it a voice.*

> Written on December 14, 2026. Claude Code has since added voice calls, in beta on some plans;
> the README says how the two compare.

## 2. Goals, non-goals, anti-goals

**Goals**
- `brew install claudible` (also `cargo install claudible`), then `claudible setup`, and Claude Code talks.
- One Rust binary; no Python, no Swift toolchain, no separate helper.
- Default voice works instantly with no download (macOS `say`); a higher-quality
  voice (Kokoro) is an opt-in upgrade, offered at first run and later in settings.
- The app does its own installs: hook wiring, model download, login-item. When
  anything fails (permissions, network, disk), it says exactly what failed, why,
  and how to fix it.
- Real configuration: voice, speed, engine, what gets skipped, how much is read.
- Menu-bar control: mute/unmute, stop, repeat last, settings.
- Optional **transcript archive**: every conversation turn written as Markdown to a
  separate dump folder, for later reuse (notes, search, knowledge bases).
- Fully reversible: `claudible uninstall` removes everything it added.

**Non-goals (v0.1)**
- Speech *input* (Claude Code has its own).
- Linux and Windows. The architecture keeps them possible; v0.1 ships macOS only.
- A full GUI settings window. Settings live in menu submenus plus `claudible config`.
- Streaming speech while Claude is still typing (we read the finished reply).
- Voice cloning, translation, or any cloud TTS.

**Anti-goals (would be a failure even if it technically works)**
- Reading code, commands, or file paths aloud and driving the user mad.
- Silently rewriting or corrupting the user's `settings.json`.
- Any telemetry, or any network traffic other than the opt-in model download.
- A first-run experience that stalls on a 350 MB download.
- Leaving junk behind on uninstall.

## 3. Constraints

- Hooks receive JSON on stdin including `transcript_path`; the Stop hook must
  return fast (speech runs detached) so Claude Code is never blocked.
- `~/.claude/settings.json` is shared with the user's other hooks and settings
  and must be merged, never overwritten.
- Homebrew distributes a small binary; the Kokoro model (~326 MB model +
  ~28 MB voices) cannot ship in the bottle and is fetched by the app.
- Must work on Apple Silicon and Intel Macs.
- Kokoro needs a text-to-phoneme step (espeak-ng) that has no first-class pure-Rust
  implementation. This is the main technical risk (see section 7).

## 4. Approaches considered

- **A. One Rust binary with subcommands and the menu bar built in. (chosen)**
  `tray-icon` + `tao` for the native menu bar, `ort` for ONNX, no Swift.
  Trade-off: Kokoro phonemization must be solved in Rust (v0.1, spiked first).
- **B. Rust CLI plus a Swift menu-bar helper.** Slightly more native UI, but two
  build pipelines and a Swift compiler needed at install. Rejected: against "one
  brew command, lightweight".
- **C. Rust wrapper around a managed Python venv reusing `speak.py`.** Fastest
  route to Kokoro, but keeps Python/pip as a dependency and the most ways for
  installs to fail on other people's machines. Rejected.

Language: Rust over Go (decided by the owner as outcome, then confirmed): the
`ort` ONNX runtime, `tray-icon`, and crates.io publishing fit; Go's ONNX and
tray options are weaker and lean on cgo.

## 5. The design

### 5.1 Commands

| Command | Purpose |
|---|---|
| `claudible setup` | Interactive first run: engine choice, voice, install hooks, optional menu bar + login item. Re-runnable. |
| `claudible speak` | **Stop hook.** Reads hook JSON on stdin, finds the last assistant text in the transcript, cleans it, speaks it detached. |
| `claudible stop` | **UserPromptSubmit hook** and menu action. Stops current speech. |
| `claudible menubar` | Runs the menu-bar app (a long-running process; optional for speech). |
| `claudible mute` / `unmute` / `toggle` | Flip the mute flag; `mute` also stops speech. |
| `claudible config` | Interactive settings (and `config get/set <key> [value]`). |
| `claudible say-test` | Speak a sample with current settings. |
| `claudible doctor` | Check hooks present, engine usable, model intact, permissions, login item; print fixes. |
| `claudible uninstall` | Remove hooks, login item, state; `--purge` also removes models. |

### 5.2 Hooks and `settings.json` merge

`setup` adds, idempotently:
- `Stop` → `claudible speak`
- `UserPromptSubmit` → `claudible stop`

Merge rules: parse as JSON; write a timestamped backup (`settings.json.claudible-bak`)
before the first change; add our entries only if absent (identified by the command
string); never reorder or drop existing hooks; write atomically (temp file + rename);
if the file is missing, create it; if it is not valid JSON, **stop and report**
rather than guess. `uninstall` removes only entries whose command starts with
`claudible`.

### 5.3 Text cleaning (port of `speak.py`'s `clean()`, with tests)

Drop: fenced (``` and ~~~) blocks (replaced by a short "code block skipped" cue,
configurable), indented code, `$ ` command lines, inline code spans unless a lone
plain word, bare file paths (including `path:line`), tables. Keep prose.
Transform: markdown links to link text, URLs to "link", headings to sentences.
Then chunk into ~250-character sentence groups for speech. Cleaning rules are
unit-tested against a corpus of real Claude Code replies.

### 5.4 Engines

- **`say` (default):** shells out to macOS `say` with `-v <voice>` and `-r <wpm>`.
  Zero download. Voice list from `say -v ?`.
- **Kokoro (opt-in, v0.1):** local ONNX inference. Downloaded on opt-in to
  `~/.local/share/claudible/models/` with progress, resume, and SHA-256 verification.
  Voices selectable (e.g. `af_heart`), speed 0.5-2.0. Playback via `afplay`/native
  audio. If Kokoro fails at runtime, **fall back to `say` and log why** (and tell
  the user in `doctor`), never go silent.
  Inference runs on the CPU only: the ONNX session is built with the `PreferCPU`
  auto-device policy, because ort's default policy would register CoreML on macOS
  (which intermittently failed with "Failed to create MLModel"). Measured on the
  development machine with CPU only: about 0.75 to 0.9 s for session load plus the first
  run (cold), about 0.45 s for a warm run of a 3 s sentence (5 runs of the ignored
  real-model test). This supersedes the earlier 3.2 to 4 s cold figures, which
  included CoreML.
- The engine is a trait (`Engine::speak(chunks, opts)`), so other engines can be added.

### 5.5 Menu bar

> Historical: the menu was redesigned for 0.1.0 (a click opens it, one Voice list, single-colour
> icons). The README shows the current one.

Left-click: toggle mute (icon 🔊 / 🔇). Right-click menu:
- Mute / Unmute voice
- Stop current reading
- Repeat last reply  *(proposal)*
- Voice ▸ (list), Speed ▸ (Slow, Normal, Fast, Faster), Engine ▸ (System voice / Kokoro, with
  "Download Kokoro…" when absent)
- Read ▸ Everything / Short summary (first N sentences) / Only the final answer  *(proposal)*
- Speak code-block notice on/off  *(proposal)*
- Test voice
- Start at login (toggle; writes/removes a LaunchAgent only on explicit user click)
- Run doctor…, About, Quit

Menu state is read from config and the mute flag; it re-polls so changes from the
CLI show up. The menu-bar process is the only long-running one; the hooks are
short-lived. It does not hold the Kokoro session: each reply is spoken by its own
short-lived `claudible speak` process, which loads the model every time (see 5.4).
A warm background process that keeps the model loaded is possible future work.

### 5.6 State and config

- Config: `~/.config/claudible/config.toml` (engine, voice, speed, read-mode, skip rules).
- State: `~/.config/claudible/muted` (mute flag), PID file in the user temp dir.
- Models: `~/.local/share/claudible/models/`.
- Single source of truth for the CLI and menu bar.

### 5.7 Errors

Every failure is a typed error carrying **what failed, why, and the fix** (e.g.
"Can't write ~/.claude/settings.json: permission denied. Run
`chmod u+w ~/.claude/settings.json` or re-run with the file writable."). Shown in the
terminal during `setup`/`doctor`, and as a macOS notification when it happens in the
menu bar. Hook invocations never print to Claude Code's UI; they log to
`~/.local/state/claudible/claudible.log`.

### 5.8 Transcript archive (opt-in, asked at `setup`)

When enabled, the Stop hook also appends the new turns of the conversation to a Markdown file
in a separate dump folder. Default location (my call): `~/Documents/claudible/transcripts/`,
configurable via `claudible config` and the menu.
- One file per session: `<project>/<YYYY-MM-DD>-<session-id>.md`, with frontmatter
  (`session`, `project`, `started`, `source: claude-code`) so it drops cleanly into any notes tool.
- Content: user prompts and assistant text, in order; tool calls collapsed to one line
  (name + short argument) rather than dumped in full.
- Incremental and idempotent: a per-session offset is kept in state, so each hook run appends only new turns.
- Local only, never uploaded. `setup` warns that transcripts may contain code and secrets, and the
  folder is created `0700`. A `--redact` pass for obvious secret patterns is a later option.
- Independent of voice: works while muted, and can be enabled without speech if wanted.

### 5.9 Distribution

- `cargo install claudible` (crates.io, name verified free 2026-12-14).
- Homebrew tap `homebrew-claudible` with a formula serving prebuilt
  arm64 + x86_64 binaries from GitHub Releases (built by `cargo-dist`/CI).
  Later a request to homebrew-core once it has users.
- License: MIT OR Apache-2.0 (my call).
- Repo: its own public repository, `github.com/Athreyas/claudible`.

## 6. Phases

0. **Spike (first, time-boxed):** Kokoro phonemization in Rust, and a `tray-icon` right-click/submenu
   prototype. Kokoro is now part of v0.1, so this decides the phonemizer before the rest is planned.
1. **v0.1:** cleaner + `say` engine, `speak`/`stop`, `setup` + settings merge, mute/unmute,
   menu bar with the full menu in 5.5 **including Kokoro** (opt-in download, voice and speed pickers,
   fallback to `say`), config, transcript archive, doctor, uninstall, Homebrew + crates.io.
2. **Later:** Linux/Windows, per-project mute, optional settings window, more engines.

## 7. Risks and open technical question

- **Kokoro phonemizer in Rust.** Options to try in the spike: an `espeak-ng` binding crate
  with the library statically linked; shelling out to a system `espeak-ng` the app installs
  or detects; a Rust G2P port. Decision made by the spike, before planning the rest; Kokoro is in v0.1, but `say` stays the default and the fallback, so the release never depends on Kokoro working on a given machine.
- **Menu-bar crates on macOS.** `tray-icon` needs the main-thread event loop; confirm
  right-click menus and dynamic submenus behave before relying on them (quick prototype first).
- **Hook payload shape** may change between Claude Code versions; the transcript reader
  must tolerate unknown fields and degrade to silence + log, not crash.

## 8. Success criteria

- Fresh Mac, no Python: `brew install claudible && claudible setup` and the next Claude
  Code reply is spoken, with no download.
- Code blocks, commands, and paths are not read on a corpus of 50 real replies (manual review + tests).
- `setup` then `uninstall` leaves `settings.json` semantically identical to its original
  (same keys, same order, same other hooks; compared in a test). Byte-exact restore is
  available via `uninstall --restore-backup`.
- Opting into Kokoro downloads, verifies, and switches voice; killing the network mid-download
  produces a clear, resumable error.
- Menu-bar mute reflects/changes the same state as `claudible mute`.

## 9. Left to the builder

Crate layout, async vs. threads, exact notification mechanism, log rotation, CI matrix,
icon artwork, exact sentence-chunking tuning, and the Kokoro phonemizer choice (via the spike).

## 10. Calls I made (not discussed with the owner)

- Settings UI = menu submenus + `claudible config`, no standalone window in v0.1.
- State under `~/.config/claudible/`, not `~/.claude/`; existing `~/.claude/.mute` users migrate via `setup`.
- MIT OR Apache-2.0 license; no telemetry at all.
- Extra menu features marked *(proposal)*: repeat last, read-mode, code-notice toggle.
- macOS-only for v0.1.

## 11. Decisions from the builder check (my calls, flagged for review)

1. **What gets read.** Default "Only the final answer" = the last assistant message
   that contains text (matches today's `speak.py`). "Everything" = all assistant text since the
   last user prompt. "Short summary" = first 3 sentences of the final answer.
   Repeat last reply, Read modes, and the code-notice toggle **are in v0.1** (the owner
   asked for more than mute/stop/quit). Each adds a config key; the last reply is stored
   at `~/.local/state/claudible/last.txt`.
2. **Concurrency.** A new reply **interrupts** the one in progress (same as today).
   The PID file records PID plus process start time; before killing, verify the process
   is ours (guards against a recycled PID). The menu bar communicates with hooks through
   files only (mute flag, config, last.txt); no socket in v0.1.
3. **PATH.** `setup` writes the **absolute, symlink-resolved stable path** of the running
   binary (e.g. `/opt/homebrew/bin/claudible`, not the Cellar path) into the hook commands.
   Our entries are recognised by: executable file name is `claudible` and subcommand is
   `speak` or `stop`. Idempotency and uninstall use that rule, not a string prefix.
4. **Existing hooks and migration.** `setup` detects hooks that call `speak.py` or other
   known speakers and offers (with consent) to remove them to avoid double reading; the
   removed entries are kept in the backup. Migration copies only the mute flag
   (`~/.claude/.mute`). Existing Stop/UserPromptSubmit hooks in any valid shape (matcher
   groups, hook arrays) are preserved; ours is appended in the same shape the file already uses.
5. **Kokoro sources.** Model and voices come from the kokoro-onnx GitHub release
   (v1.0 files); SHA-256 hashes are pinned in the binary at release time. Exact URLs and
   hosting are confirmed during the Kokoro spike.
6. **Defaults.** Engine `say`; voice = system default; speed "Normal" (about 200 wpm, close
   to today's 1.1x Kokoro); read mode "final answer"; code-notice on.
7. **Signing.** The owner has an Apple Developer ID. v0.1 still works without it (brew/cargo
   binaries are ad-hoc signed; brew-fetched files carry no Gatekeeper quarantine), but we
   will **sign and notarize the release binaries in CI** so direct downloads and login-item
   launch are never blocked. Certificate and notarization credentials stay in CI secrets, never in the repo.

## 12. Owner decisions (2026-12-14)

- Approved: read modes and configuration options; interrupt-not-overlap; Repeat last reply.
- Consent given to remove the owner's own old `speak.py` hooks during `setup` on their machine
  (for other users `setup` still asks first).
- **Kokoro downloads move into v0.1** (see section 6).
- **Transcript archive added** (section 5.8).
- Apple Developer ID available: sign and notarize releases (section 11, item 7).
- Publishing target: personal GitHub, `github.com/athreyas/claudible`.

## 13. Owner decisions on licensing, platform and Kokoro (2026-12-14, after the spike)

- **License: MIT OR Apache-2.0 (route B).** Kokoro's phonemizer is espeak-ng (GPL-3). claudible does **not** link it; it runs the system `espeak-ng` as a separate process. The Homebrew formula declares it as a dependency; `cargo install` users run `brew install espeak-ng`. `doctor` checks it is present and prints that fix. Token IDs must be re-validated against the reference corpus through the command-line tool (the spike's 20/20 was via the static library).
- **Platform: Apple Silicon Macs only** (the Macs that natively support MLX). Intel is unsupported: release builds are `aarch64-apple-darwin` only, the README prerequisites say so, and `doctor` explains an unsupported CPU. This supersedes the Intel line in section 3.
- **Cold load is documented, not hidden.** The README states that Kokoro takes about 0.75 to 0.9 s to load on one Apple Silicon machine (dev/test build, warm file cache; measured at 0.74 to 0.91 s on CPU only after CoreML auto-registration was disabled; the earlier 3.2 s figure included CoreML). The Kokoro session is **not** kept in the menu-bar process: the short-lived speaking process loads it on every reply, so the cold cost (measured at 0.74 to 0.91 s, warm runs about 0.42 to 0.47 s in the same test) is paid per reply while Kokoro is selected. A warm daemon that keeps the model loaded is possible future work. The `say` engine has no such cost.
- Spike decisions kept: `ort` for ONNX inference, `tray-icon` + `tao` for the menu bar. See `docs/spikes/2026-kokoro-phonemizer.md`.
