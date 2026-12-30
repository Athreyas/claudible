# The Sezit guide

Sezit is said SEZ-it, just like "says it".

Everything the [README](../README.md) leaves out: what setup changes, every
command and setting, where files live, the limits, and how to fix problems.

- [Install options](#install)
- [Setup in detail](#setup-in-detail)
- [Menu bar](#menu-bar)
- [Voices](#voices)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Commands](#commands)
- [Configuration](#configuration)
- [Upgrade](#upgrade)
- [Moving from Claudible](#moving-from-claudible)
- [Requirements and honest limits](#requirements-and-honest-limits)
- [Privacy](#privacy)
- [Troubleshooting](#troubleshooting)
- [Uninstall](#uninstall)
- [What has been tested](#what-has-been-tested)

<p align="center">
  <img src="images/how-it-works.svg" alt="Flow diagram: Claude Code reply, Stop hook, cleaning, voice, speakers; a new prompt stops the speech" width="900">
  <br><sub>Illustration of how a reply becomes speech.</sub>
</p>

## Install

Apple Silicon Macs only (see [Requirements and honest limits](#requirements-and-honest-limits)).

You need Rust 1.95 or newer (the minimum comes from dependency declarations and has not been tested on 1.95 itself). Install a current toolchain from https://rustup.rs: the `rustc` from a Linux distro or Homebrew is often older.

Pick the first option that works:

1. From crates.io:

   ```sh
   cargo install sezit
   ```

2. From the git tag:

   ```sh
   cargo install --git https://github.com/Athreyas/sezit --tag v0.2.0
   ```

3. From a clone of the repository (works at any time):

   ```sh
   git clone https://github.com/Athreyas/sezit && cd sezit && cargo install --path .
   ```

### The Mac app or cargo?

Both are the same program. They share the settings, voices, transcripts, hooks and login item, and make the same checks.

| | Mac app | cargo |
|---|---|---|
| Pick it if | you'd rather click than type | you live in the terminal, or set up Macs with scripts |
| Install | `packaging/app.sh --install` in a clone; there is no ready-made download yet | `cargo install sezit` |
| Connect | the button in its window | `sezit setup` |
| Update | `git pull`, then `packaging/app.sh --install` again | `sezit upgrade` |
| `sezit` in a terminal | `/Applications/Sezit.app/Contents/MacOS/sezit` | `sezit` |

You need only one. With both, the one you connected last is the one Claude Code runs and the one that opens at login: press **Use This Copy** in the app's window, or run `sezit setup` for cargo's. Then the other can go, with `cargo uninstall sezit` or by moving the app to the Trash. If you remove the one in use, the other says so, in its window or in `sezit doctor`, and offers to take over. Don't run `sezit uninstall` for this: it removes the hooks and settings that both use.

The build compiles ONNX Runtime bindings and the menu-bar crates and takes several minutes.

**Homebrew** is planned. The tap does not exist yet, so there is no `brew install sezit`.

Building from source makes the `ort` crate download a prebuilt ONNX Runtime
from cdn.pyke.io at **build time**. That is a supply-chain consideration if you
audit what your builds fetch.

The default system voice does not need espeak-ng. If you choose Kokoro, `sezit setup` (and `sezit kokoro install`) checks that there is an espeak-ng that works, wherever Homebrew, MacPorts or your `PATH` keeps it. If there isn't, it asks whether Homebrew should install it, or repair the one that's broken. So do `sezit doctor`, the menu's Voice list and Settings, under Voice. Nothing is installed without your yes. Until it works, replies are read in the Mac's own voice.

## Setup in detail

`sezit setup` is interactive and can be re-run safely. It asks:

1. Which voice: the system voice (instant), or Kokoro (offers the roughly 350 MB download now; you can skip it and run `sezit kokoro install` later).
2. If it finds another speaker hook in your settings (for example an old script that also reads replies), whether to remove it so replies are not read twice.
3. Whether to save a Markdown transcript of each conversation (off by default; see [Privacy](#privacy)).
4. Whether to start the menu-bar app at login.

What it changes:

- Adds two hooks to `~/.claude/settings.json`: a `Stop` hook running `sezit speak` and a `UserPromptSubmit` hook running `sezit stop`. Existing hooks are kept, in order. The file is parsed, never guessed at: if it is not valid JSON, `setup` stops and tells you.
- Before the first change to an existing `settings.json` it saves a backup next to it, `~/.claude/settings.json.sezit-bak`. The backup is made only if none exists yet, so it keeps the settings as of the first install.
- Writes `~/.config/sezit/config.toml` with your choices.
- Only if you say yes: writes a login item (a LaunchAgent in `~/Library/LaunchAgents`) that starts the menu-bar app.

The hooks use the absolute path of the sezit binary (once a Homebrew tap exists, for Homebrew installs it will be the stable `bin` path so `brew upgrade` keeps working).

The next Claude Code reply is spoken; the hooks speak without the menu-bar app running. The menu-bar app is optional: the login item starts it right away and at every login, or run `sezit menubar` yourself (it blocks the terminal, so use a spare terminal tab or run it in the background). `sezit say-test` speaks a sample with your current settings.

If you chose the system voice first and later run `sezit kokoro install` on its own, switch with `sezit config set engine kokoro`.

<p align="center">
  <img src="images/terminal.svg" alt="Terminal-style rendering of sezit --version, sezit doctor and sezit config output" width="760">
  <br><sub>Illustration of real command output (run against a scratch home folder). Not a screenshot.</sub>
</p>

## Menu bar

The icon is a voice leaving a point and fanning out; a slash runs through it while muted. It is one colour, white or black to match your other menu-bar icons. Click it to open the menu. The menu-bar app is optional; speech works without it.

No icon in the menu bar? If your menu bar is full, macOS parks overflow status items off-screen (observed on macOS 26.7 with the icon placed far outside the visible display area). Quit or hide other menu-bar items or use a menu-bar manager. Speech and the hooks work without the icon; `sezit mute`, `unmute`, `toggle` and `stop` work from a terminal.

- **Mute** (or Unmute), **Stop Reading** and **Repeat Last Reply**, each with its keyboard shortcut. Stop Reading is dimmed when nothing is being read.
- **Voice**: every voice in one list. The natural Kokoro voices come first, once espeak-ng works; until then there is a row to install or repair it, and after that the voices' download. Then come the system voices. Choosing one is all it takes to switch. Play Sample lets you hear it.
- **Speed**: Slow, Normal, Fast, Faster.
- **Read Aloud**: Final Answer, Everything Since My Prompt or Short Summary, and whether to announce skipped code.
- **Save Transcripts** and **Open at Login**.
- **Settings…** (⌘, while the menu is open) opens the [settings window](#settings-window).
- **Check for Problems**, **About Sezit**, **Quit Sezit**.

The menu and `sezit` commands read and write the same files, so a `sezit mute` in a terminal is reflected in the menu.

### Settings window

A native window with every setting, for when you would rather not use a terminal:

- **General**: whether Claude Code is connected and whether the last reply was read aloud (and if not, why), open at login, a health check with fixes (the same as `sezit doctor`), and uninstall.
- **Voice**: every voice with a Play button, so you can hear one before you choose it, and the speed. It always shows whether espeak-ng is there and works, with a button to install or repair it; the natural voices and their download appear once it does.
- **Reading**: what is read aloud, how long a short summary is, whether skipped code is announced, and saved transcripts and their folder.
- **Shortcuts**: click a shortcut and press the new keys.
- **Updates**: the version you have, and a newer one when there is one.

The window, the menu and the command line all change the same settings file, so use whichever you like.

## Voices

```sh
sezit voices                           # voices for your engine, * marks the current one
sezit say-test --voice "Daniel"        # hear one without changing anything
sezit config set voice "Daniel"        # choose it (Kokoro: config set kokoro_voice am_adam)
```

**For a natural, human-sounding voice, use Kokoro.** `sezit voices --engine kokoro` lists its English voices with the most natural first (Heart, Bella, Nicole, Emma, Michael, Fenrir, Puck, George, Fable, following the grades in the Kokoro model card); the rest are under "More Natural Voices" in the menu. The natural voices are listed, here, in the menu and in Settings, only once espeak-ng is there and works: until then you see how to install or repair it. A natural voice you had chosen stays your choice, and is used again when espeak-ng is back. Until the model is downloaded, the menu's Voice list offers the download and the system voice is used. Try one with `sezit say-test --voice bm_george` even while the system voice is active.

Sound-effect voices (Bells, Bubbles, Zarvox...) and non-English Kokoro voices are hidden; `--all` shows them. Better system voices (Premium and Enhanced) can be added in System Settings > Accessibility > Spoken Content > System voice > Manage Voices.

## Keyboard shortcuts

While the menu-bar app runs, these work from any app:

| Shortcut | Action | Setting |
|---|---|---|
| ⌃⌥S (`ctrl+alt+s`) | Stop the current reading | `shortcut_stop` |
| ⌃⌥R (`ctrl+alt+r`) | Repeat the last reply | `shortcut_repeat` |
| ⌃⌥M (`ctrl+alt+m`) | Mute / unmute | `shortcut_mute` |

Change one in Settings, under Shortcuts, or with `sezit config set shortcut_stop cmd+shift+f5`. In a terminal, `sezit config set shortcut_stop off` turns it off. A shortcut is modifiers (`ctrl`, `alt`/`option`, `shift`, `cmd`) plus one key (a letter, digit or F1 to F12), and must include `ctrl`, `alt` or `cmd`. The menu bar picks up changes within a second. If another app already owns a combination, sezit shows a notification and skips it.

## Commands

| Command | What it does |
|---|---|
| `sezit setup` | Guided first-time setup (see above). Re-runnable. |
| `sezit speak` | The `Stop` hook. Reads the hook JSON on stdin, speaks the reply in a detached background process, and returns at once. |
| `sezit stop` | The `UserPromptSubmit` hook. Stops the reading in progress. |
| `sezit mute` / `unmute` / `toggle` | Change the mute flag. `mute` also stops the current reading. `toggle` prints `muted` or `unmuted`. |
| `sezit say-test [--voice <name>]` | Speak a short sample with the current config, or with another voice without changing the config. |
| `sezit voices [--engine say\|kokoro] [--all]` | List the voices you can choose; `*` marks the current one. |
| `sezit menubar` | Run the menu-bar app (a long-running process that blocks its terminal; optional for speech). |
| `sezit config` | Print all settings. |
| `sezit config get <key>` | Print one setting. |
| `sezit config set <key> <value>` | Change one setting. |
| `sezit kokoro install [--from <dir>]` | Download the Kokoro model (about 350 MB), or with `--from` install the two files from a folder you already have (checked by SHA-256). Then run `sezit config set engine kokoro` to use it. |
| `sezit upgrade [--check]` | Install the newest release over this one and restart the menu-bar app. `--check` only says whether one exists. |
| `sezit kokoro status` | Show whether the model is installed and where. |
| `sezit doctor` | Check hooks, engine, model, permissions and other speakers, and say what became of the last reply. Prints a fix for each problem, offers in a terminal to do it, and exits non-zero if any check still fails. |
| `sezit uninstall [--purge] [--restore-backup]` | Remove hooks, login item and sezit's own files (see [Uninstall](#uninstall)). |

`sezit --help` and `sezit <command> --help` list the same options.

## Configuration

Settings live in `~/.config/sezit/config.toml` and are shared by the CLI and the menu bar. Change them with `sezit config set <key> <value>` or in the [settings window](#settings-window). Unknown keys in the file are ignored; a missing file means defaults.

### All settings and allowed values

| Key | Default | Allowed values |
|---|---|---|
| `engine` | `say` | `say`, `kokoro` |
| `voice` | none (system default) | a voice name from `say -v ?` (for example `Samantha`), or `none` to reset. Used by the `say` engine. |
| `speed` | `normal` | `slow`, `normal`, `fast`, `faster` (about 160, 200, 240, 280 words per minute for `say`; 0.9, 1.1, 1.3, 1.5 for Kokoro) |
| `read_mode` | `final-answer` | `final-answer` (the last message that has text), `everything` (all assistant text since your last prompt), `summary` (the first few sentences of the final answer) |
| `summary_sentences` | `3` | a whole number from 1 to 255; used by `summary` |
| `code_notice` | `true` | `true`, `false`. Say a short "code block skipped" cue where code was removed. |
| `archive_enabled` | `false` | `true`, `false`. Write Markdown transcripts. |
| `archive_dir` | `~/Documents/sezit/transcripts` | an absolute path (a leading `~/` is expanded); relative paths are rejected |
| `kokoro_voice` | `af_heart` | a Kokoro voice name, for example `af_heart` or `am_adam` |
| `shortcut_stop` | `ctrl+alt+s` | a shortcut such as `cmd+shift+f5`, or `off` (see [Keyboard shortcuts](#keyboard-shortcuts)) |
| `shortcut_repeat` | `ctrl+alt+r` | same |
| `shortcut_mute` | `ctrl+alt+m` | same |
| `check_updates` | `true` | `true`, `false`. The menu-bar app checks crates.io for a newer version and offers it in the menu. |

### Where files live

| What | Where |
|---|---|
| Settings | `~/.config/sezit/config.toml` (and `config.toml.broken`, the old file, if a setting had to be reset) |
| Mute flag (the file exists while muted) | `~/.config/sezit/muted` |
| Kokoro model files | `~/.local/share/sezit/models/` |
| Log, last reply, what became of it, speaker pid | `~/.local/state/sezit/` (`sezit.log`, `last.txt`, `heard.json`, `speaking.pid`) |
| Hooks and backup | `~/.claude/settings.json`, `~/.claude/settings.json.sezit-bak` |
| Login item | `~/Library/LaunchAgents/` (only if you enabled it) |
| Transcripts (opt-in) | `~/Documents/sezit/transcripts/<project>/<date>-<session>.md` by default |

If you set `SEZIT_HOME`, it replaces `~` for sezit's own files; `CLAUDE_HOME` replaces `~/.claude`. Both exist mainly for testing. If you moved Claude Code's folder with `CLAUDE_CONFIG_DIR`, sezit follows it, as long as it is set where you run `sezit setup`.

## Upgrade

```sh
sezit upgrade --check   # is there a newer version?
sezit upgrade           # install it and restart the menu-bar app
```

The menu-bar app also tells you: when a newer release exists, the top of its menu shows "Update to Sezit <version>", which runs `sezit upgrade` for you.

`upgrade` asks crates.io for the newest release (a release candidate also follows newer release candidates; a stable version only stable ones), runs `cargo install sezit --version <new> --locked`, and restarts the menu-bar app if it is running. Hooks, settings, the Kokoro model and transcripts are kept; there is no need to run `setup` again. A Homebrew install is pointed to `brew upgrade sezit`.

## Moving from Claudible

Sezit was called Claudible up to 0.1.0-rc.4. It's a new package under the new
name, so `claudible upgrade` can't bring you here. Two commands do:

```sh
cargo install sezit
sezit setup          # press Return to keep each choice
```

Setup finds Claudible and takes over from it:

- Claude Code's two hooks run Sezit instead. Your other hooks stay as they are.
- Your settings, mute, last reply and downloaded Kokoro voice move over. Nothing is downloaded again.
- The Claudible menu-bar app quits. If it started at login, Sezit does now.
- The backup of `settings.json` from before Claudible moves too, so `sezit uninstall --restore-backup` still brings back the original.
- Saved transcripts stay in the folder they are in, and new ones go there too.

Then restart any open Claude Code session, because it may still use the old hooks, and remove the old program with `cargo uninstall claudible`.

**To go back**, run `sezit uninstall` and then `claudible setup`. Your settings start from the defaults. If you use Kokoro, keep its voice with `claudible kokoro install --from ~/.local/share/sezit/models`.

## Requirements and honest limits

- **Apple Silicon Macs only.** Intel Macs are not supported: release builds are `aarch64-apple-darwin` only, and `sezit doctor` flags an unsupported CPU. Only macOS 15 and 26.7 on Apple Silicon have been tested. Apple Silicon Macs need macOS 11 or newer, which is also the default deployment target the Rust compiler uses for `aarch64-apple-darwin`, but whether sezit and its dependencies work on every version from 11 up has not been checked.
- **espeak-ng is required only for the Kokoro voice.** `sezit setup` tries it, and offers to have Homebrew install or repair it (`brew install espeak-ng`); without Homebrew, install that first from https://brew.sh. The default system voice needs nothing extra.
- **Kokoro needs a one-time download of about 350 MB** (a 326 MB model and a 28 MB voices file) from github.com. Files are checked against SHA-256 hashes pinned in the program.
- **Kokoro is slow to start.** Loading the model and producing the first audio took about 0.75 to 0.9 s in five runs on one Apple Silicon machine (dev/test build, warm file cache; warm runs about 0.42 to 0.47 s in the same test); your numbers will vary, and a first run after boot that reads the 326 MB model from disk may be slower. Because the Stop hook runs sezit in a short-lived process, that cost is paid on **every reply** while Kokoro is selected. A warm background process that keeps the model loaded is future work.
- **Kokoro runs on the CPU only** (ONNX Runtime with only the CPU execution provider; no GPU or Neural Engine acceleration is used).
- **The `say` voice is instant.** If Kokoro fails at run time, sezit falls back to `say` and logs why; it does not go silent.
- Speech starts after Claude Code finishes a reply, not while it is typing.
- **On a work Mac, your company can turn off your own hooks** (the managed setting `allowManagedHooksOnly`). sezit can't speak then, and it doesn't try to get around it: ask your administrator.
- **One reading at a time.** All Claude Code sessions share it: when a second session finishes, its reply replaces the one being read, and a new prompt in any session stops the reading.

## Privacy

- No telemetry. No accounts. Your replies never leave your Mac.
- One thing uses the network on its own: the menu-bar app asks crates.io whether a newer version exists, about 20 seconds after it starts and then every 6 hours. It requests the public version list and sends nothing about you. When there is a newer version, the Mac app also asks github.com whether that version has an app to download. Turn it off with `sezit config set check_updates false`.
- Two things use it when you ask: the Kokoro download (from github.com), and `sezit upgrade` (crates.io, then `cargo install`).
- Everything else runs locally: reading the transcript, cleaning the text, speech.
- **Transcripts may contain code and secrets.** The archive is opt-in and off by default. When on, folders are created with mode 0700 and files with 0600. Transcripts are never uploaded and never deleted by sezit.
- The text of the latest reply is kept in `~/.local/state/sezit/last.txt` so "Repeat Last Reply" works. It holds one reply, replaced each time, and `sezit uninstall` deletes it. The log keeps about 2 MB at most. State files (last reply, speaker pid, log) are created with mode 0600 inside a 0700 directory.
- The default archive location is under `~/Documents`, so macOS may show a privacy prompt for your terminal app the first time transcripts are saved. Allow it, or pick another folder with `sezit config set archive_dir /path`.

## Troubleshooting

- **Run `sezit doctor` first.** It lists what is wrong and how to fix it. In a terminal it then offers to do it: point Claude Code to this copy, reset a setting that can't be used, download the natural voices, or have Homebrew install or repair espeak-ng. It asks before each one.
- **Nothing is spoken.** Check you are not muted (run `sezit unmute`, or look for a slash through the menu-bar icon). Check `sezit doctor` shows both hooks installed: it also says what became of the last reply, and whether your settings or your organization's keep Claude Code from running hooks. If no reply has arrived yet, restart Claude Code sessions that were open before setup. Only sessions on this Mac are read, not cloud ones. Try `sezit say-test`. Then read the log: `~/.local/state/sezit/sezit.log`. Hooks never print into Claude Code, so the log is where failures go. If Kokoro is selected but espeak-ng or the model is missing, sezit falls back to the system voice.
- **Replies are read twice.** An older speaker hook (such as a previous script) is still in `~/.claude/settings.json`. Re-run `sezit setup` and accept the removal, or remove it by hand. `sezit doctor` flags this.
- **A reading will not stop or you want silence now.** `sezit stop`, or `sezit mute` to also keep later replies quiet. This is the same flag as the menu's mute item.
- **No icon in the menu bar?** If your menu bar is full, macOS parks overflow status items off-screen (observed on macOS 26.7 with the icon placed far outside the visible display area). Quit or hide other menu-bar items or use a menu-bar manager. Speech and the hooks work without the icon; `sezit mute`, `unmute`, `toggle` and `stop` work from a terminal.
- **Kokoro download fails with `UnknownIssuer` or another certificate error.** Your network inspects HTTPS with its own root certificate (common at work). sezit trusts the certificates in the macOS keychain, like Safari, so this means that root is not trusted there; IT can install it. Or download the two files with curl and check them:

  ```sh
  mkdir -p ~/.local/share/sezit/models && cd ~/.local/share/sezit/models
  curl -fLO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx
  curl -fLO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin
  shasum -a 256 -c <<'EOF'
  7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5  kokoro-v1.0.onnx
  bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d  voices-v1.0.bin
  EOF
  sezit kokoro status
  ```

  Both lines must say `OK`. Already have the two files somewhere else (for example from an earlier Kokoro setup)? `sezit kokoro install --from <that folder>` checks their SHA-256 and copies them in. A proxy set in `HTTPS_PROXY` is used by `sezit kokoro install` run from a terminal.
- **Kokoro delay before each reply.** Expected, see the limits above. Switch back with `sezit config set engine say`.

## Uninstall

```sh
sezit uninstall
```

removes sezit's hooks from `~/.claude/settings.json` (only entries that run `sezit speak` or `sezit stop`), the login item, the config, mute flag, log, last reply and other state files. It stops any reading and quits the menu-bar app. It leaves your other hooks alone.

- `sezit uninstall --purge` also deletes the downloaded Kokoro models.
- `sezit uninstall --restore-backup` restores `settings.json.sezit-bak` instead of removing hooks. The backup is created only if none exists and is never deleted by `uninstall`, so it holds your settings as of the **first** install. **Restoring it discards all changes made to `settings.json` since that first install.**
- `uninstall` leaves `settings.json.sezit-bak` behind. Transcripts you saved are never deleted.
- Remove the program itself with `cargo uninstall sezit`.

## What has been tested

As of **v0.2.0**, the first full release (0.1.0 was never published).

Verified:

- Unit and integration tests (text cleaning against a corpus of sample replies, settings merge and removal, setup and uninstall flows, config, archive, doctor, menu model and actions).
- An acceptance script (`scripts/acceptance.sh`) that, in scratch directories with a fake `say`, checks that `setup` then `uninstall` leaves `settings.json` semantically identical, that mute and config work through the CLI, that code, paths and backticks are not spoken, that `stop` ends a reading, and the `doctor` exit codes.
- Phonemizer parity: with the real `espeak-ng`, the Kokoro token IDs match the reference implementation on 20 of 20 test sentences.
- Real Kokoro model synthesis runs and produces audio.
- CI (format, clippy, tests) runs on GitHub's Apple Silicon runners; the release workflow builds, packages and publishes the GitHub release.
- `cargo install` from crates.io built and ran for each Claudible release candidate, in a clean install directory.
- Moving from a real Claudible 0.1.0-rc.4 install, with its login item, settings and Kokoro voice, and going back to it.
- A plain `cargo install` of this version builds on a clean Apple Silicon Mac, and a script went through the whole journey there: setup (twice), the login item through launchd, every menu and submenu with real clicks, the keyboard shortcuts, mute, stop, repeat, restarting after an upgrade, the Kokoro download (also failing, damaged and offline), and uninstall.
- The settings window: a script pressed its buttons in every pane on macOS 15, connected Claude Code, installed and repaired espeak-ng, and moved over between the app, cargo's copy and Claudible.
- The same install from the packed crate, then the real Claude Code (with a stand-in for its API), in new sessions and in one left open: replies were read aloud with espeak-ng missing, present, and broken in two ways, and `setup`, `doctor` and `kokoro install` each put it right with Homebrew.

Not verified yet:

- Nobody has listened to the audio quality and compared it with the previous Python-based voice.
- The menu and the global keyboard shortcuts have been driven by a script on macOS 15, not yet by a person on macOS 26.
- How a directly downloaded binary behaves under Gatekeeper is unverified until release signing and notarization are set up. Release builds are signed and notarized only when the maintainer has configured the signing credentials; otherwise they are unsigned.
- The Homebrew formula and tap are untested, and the tap does not exist.
- The Kokoro timings come from the dev/test profile of one machine with a warm file cache; a first run after boot reading 326 MB from disk may be slower.
- The minimum Rust version (1.95) comes from dependency declarations and has not been tested on 1.95 itself.
- The signing and notarization path has never been exercised.
- Intel Macs and macOS versions other than 15 and 26.7 are untested.
