<!--
  Images use absolute raw.githubusercontent.com URLs on the main branch, so
  they render on GitHub and crates.io once this branch is merged to main.
-->

<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/icon-dark.svg">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/icon-light.svg" alt="" width="72">
</picture>

# claudible

**Hear Claude Code's replies in your terminal, whichever plan you're on.**

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)
![Platform: Apple Silicon](https://img.shields.io/badge/platform-Apple%20Silicon%20macOS-lightgrey)
![Language: Rust](https://img.shields.io/badge/language-Rust-orange)
[![crates.io](https://img.shields.io/crates/v/claudible)](https://crates.io/crates/claudible)

</div>

claudible reads Claude Code's replies aloud when it finishes answering. It skips
what makes no sense spoken (code blocks, shell commands, file paths, tables), and
it lives in your menu bar so you can mute it, stop it, or repeat the last reply
with a click. It is a small Rust command-line tool for Apple Silicon Macs.

**Doesn't Claude Code talk already?** On some plans, in some places. Its
[voice calls](https://code.claude.com/docs/en/desktop#talk-to-claude-in-a-voice-call)
are in public beta on Pro, Max, Ultra and Team, in the desktop app, on the web and
in mobile cloud sessions. They are
[not available on Enterprise](https://code.claude.com/docs/en/feature-availability#availability-by-subscription-plan)
(checked December 29, 2026). If you have them and want a conversation, use them.
claudible is for everyone else, such as people whose workplace is on Enterprise or
reaches Claude through a cloud provider, and for anyone who works in the terminal.
It only needs Claude Code's hooks, which work with every plan and provider, and it
makes the speech on your Mac.

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/how-it-works.svg" alt="Flow diagram: Claude Code reply, Stop hook, cleaning, voice, speakers; a new prompt stops the speech" width="900">
  <br><sub>Illustration of how a reply becomes speech.</sub>
</p>

## ⚡ Quick start

```sh
cargo install claudible   # needs a current Rust, see Install
claudible setup           # hooks into Claude Code, asks a few questions
claudible say-test        # you should hear a short sample
```

Then ask Claude Code anything: the next finished reply is spoken. Prefer to have
your own Claude do it? Jump to [Let your own Claude set it up](#let-your-own-claude-set-it-up).

## 🎙️ What it does

| | |
|---|---|
| 🗣️ **Reads replies aloud** | Each finished reply, in the background, without slowing Claude Code down. |
| ✂️ **Skips what sounds bad** | Fenced and indented code, `$ ` command lines, inline code, file paths (including `path:line`) and tables. Links are read as their text, bare URLs as "link". |
| 🔇 **Easy to silence** | Menu-bar icon: mute/unmute, stop, repeat the last reply. Typing a new prompt cuts the speech. |
| 🎚️ **Your voice, your pace** | Pick the voice, speed, and what gets read: final answer, everything since your prompt, or a short summary. |
| 🧠 **Two voices** | The macOS system voice (`say`: instant, no download) or the optional, higher-quality Kokoro (one-time download). |
| 📝 **Optional transcripts** | Off by default: save each conversation turn as Markdown for your notes. |
| ↩️ **Fully reversible** | `claudible uninstall` removes what `setup` added. |

<a id="install"></a>

## 📦 Install

Apple Silicon Macs only (see [Requirements and honest limits](#requirements-and-honest-limits)).

You need Rust 1.95 or newer (the minimum comes from dependency declarations and has not been tested on 1.95 itself). Install a current toolchain from https://rustup.rs: the `rustc` from a Linux distro or Homebrew is often older.

Pick the first option that works:

1. From crates.io:

   ```sh
   cargo install claudible
   ```

2. From the git tag:

   ```sh
   cargo install --git https://github.com/Athreyas/claudible --tag v0.1.0
   ```

3. From a clone of the repository (works at any time):

   ```sh
   git clone https://github.com/Athreyas/claudible && cd claudible && cargo install --path .
   ```

Then, only if you want the Kokoro voice:

```sh
brew install espeak-ng
```

The build compiles ONNX Runtime bindings and the menu-bar crates and takes several minutes.

**Homebrew** is planned. The tap does not exist yet, so there is no `brew install claudible`.

Building from source makes the `ort` crate download a prebuilt ONNX Runtime
from cdn.pyke.io at **build time**. That is a supply-chain consideration if you
audit what your builds fetch.

The default system voice does not need espeak-ng. If you choose Kokoro, `claudible setup` (and `claudible kokoro install`) offers to run `brew install espeak-ng` for you, and the menu's Voice list offers to install it while it is missing.

## 🧭 Setup in detail

`claudible setup` is interactive and can be re-run safely. It asks:

1. Which voice: the system voice (instant), or Kokoro (offers the roughly 350 MB download now; you can skip it and run `claudible kokoro install` later).
2. If it finds another speaker hook in your settings (for example an old script that also reads replies), whether to remove it so replies are not read twice.
3. Whether to save a Markdown transcript of each conversation (off by default; see [Privacy](#privacy)).
4. Whether to start the menu-bar app at login.

What it changes:

- Adds two hooks to `~/.claude/settings.json`: a `Stop` hook running `claudible speak` and a `UserPromptSubmit` hook running `claudible stop`. Existing hooks are kept, in order. The file is parsed, never guessed at: if it is not valid JSON, `setup` stops and tells you.
- Before the first change to an existing `settings.json` it saves a backup next to it, `~/.claude/settings.json.claudible-bak`. The backup is made only if none exists yet, so it keeps the settings as of the first install.
- Writes `~/.config/claudible/config.toml` with your choices.
- Only if you say yes: writes a login item (a LaunchAgent in `~/Library/LaunchAgents`) that starts the menu-bar app.

The hooks use the absolute path of the claudible binary (once a Homebrew tap exists, for Homebrew installs it will be the stable `bin` path so `brew upgrade` keeps working).

The next Claude Code reply is spoken; the hooks speak without the menu-bar app running. The menu-bar app is optional: the login item starts it right away and at every login, or run `claudible menubar` yourself (it blocks the terminal, so use a spare terminal tab or run it in the background). `claudible say-test` speaks a sample with your current settings.

If you chose the system voice first and later run `claudible kokoro install` on its own, switch with `claudible config set engine kokoro`.

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/terminal.svg" alt="Terminal-style rendering of claudible --version, claudible doctor and claudible config output" width="760">
  <br><sub>Illustration of real command output (run against a scratch home folder). Not a screenshot.</sub>
</p>

## 🖱️ Menu bar

The icon is a voice leaving a point and fanning out; a slash runs through it while muted. It is one colour, white or black to match your other menu-bar icons. Click it to open the menu. The menu-bar app is optional; speech works without it.

No icon in the menu bar? If your menu bar is full, macOS parks overflow status items off-screen (observed on macOS 26.7 with the icon placed far outside the visible display area). Quit or hide other menu-bar items or use a menu-bar manager. Speech and the hooks work without the icon; `claudible mute`, `unmute`, `toggle` and `stop` work from a terminal.

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/menu.svg" alt="Illustration of the claudible menu-bar icon, its menu and its submenus" width="900">
  <br><sub>Illustration based on the real menu labels, in the default state. Not a screenshot.</sub>
</p>

- **Mute** (or Unmute), **Stop Reading** and **Repeat Last Reply**, each with its keyboard shortcut. Stop Reading is dimmed when nothing is being read.
- **Voice**: every voice in one list. The natural Kokoro voices come first (or the download, until you have them), then the system voices. Choosing one is all it takes to switch. Play Sample lets you hear it.
- **Speed**: Slow, Normal, Fast, Faster.
- **Read Aloud**: Final Answer, Everything Since My Prompt or Short Summary, and whether to announce skipped code.
- **Save Transcripts** and **Open at Login**.
- **Settings…** (⌘, while the menu is open) opens the [settings window](#settings-window).
- **Check for Problems**, **About Claudible**, **Quit Claudible**.

The menu and `claudible` commands read and write the same files, so a `claudible mute` in a terminal is reflected in the menu.

<a id="settings-window"></a>

### Settings window

A native window with every setting, for when you would rather not use a terminal:

- **General**: open at login, connect or reconnect Claude Code, a health check (the same as `claudible doctor`), and uninstall.
- **Voice**: every voice with a Play button, so you can hear one before you choose it, plus the natural voices' download and the speed.
- **Reading**: what is read aloud, how long a short summary is, whether skipped code is announced, and saved transcripts and their folder.
- **Shortcuts**: click a shortcut and press the new keys.
- **Updates**: the version you have, and a newer one when there is one.

The window, the menu and the command line all change the same settings file, so use whichever you like.

<a id="voices"></a>

## 🗣️ Voices

```sh
claudible voices                           # voices for your engine, * marks the current one
claudible say-test --voice "Daniel"        # hear one without changing anything
claudible config set voice "Daniel"        # choose it (Kokoro: config set kokoro_voice am_adam)
```

**For a natural, human-sounding voice, use Kokoro.** `claudible voices --engine kokoro` lists its English voices with the most natural first (Heart, Bella, Nicole, Emma, Michael, Fenrir, Puck, George, Fable, following the grades in the Kokoro model card); the rest are under "More Natural Voices" in the menu. Until the model is downloaded, the menu's Voice list offers the download and the system voice is used. Try one with `claudible say-test --voice bm_george` even while the system voice is active.

Sound-effect voices (Bells, Bubbles, Zarvox...) and non-English Kokoro voices are hidden; `--all` shows them. Better system voices (Premium and Enhanced) can be added in System Settings > Accessibility > Spoken Content > System voice > Manage Voices.

<a id="keyboard-shortcuts"></a>

## ⌨️ Keyboard shortcuts

While the menu-bar app runs, these work from any app:

| Shortcut | Action | Setting |
|---|---|---|
| ⌃⌥S (`ctrl+alt+s`) | Stop the current reading | `shortcut_stop` |
| ⌃⌥R (`ctrl+alt+r`) | Repeat the last reply | `shortcut_repeat` |
| ⌃⌥M (`ctrl+alt+m`) | Mute / unmute | `shortcut_mute` |

Change one in Settings, under Shortcuts, or with `claudible config set shortcut_stop cmd+shift+f5`. In a terminal, `claudible config set shortcut_stop off` turns it off. A shortcut is modifiers (`ctrl`, `alt`/`option`, `shift`, `cmd`) plus one key (a letter, digit or F1 to F12), and must include `ctrl`, `alt` or `cmd`. The menu bar picks up changes within a second. If another app already owns a combination, claudible shows a notification and skips it.

<a id="upgrade"></a>

## ⬆️ Upgrade

```sh
claudible upgrade --check   # is there a newer version?
claudible upgrade           # install it and restart the menu-bar app
```

The menu-bar app also tells you: when a newer release exists, the top of its menu shows "Update to Claudible <version>", which runs `claudible upgrade` for you.

`upgrade` asks crates.io for the newest release (a release candidate also follows newer release candidates; a stable version only stable ones), runs `cargo install claudible --version <new> --locked`, and restarts the menu-bar app if it is running. Hooks, settings, the Kokoro model and transcripts are kept; there is no need to run `setup` again. A Homebrew install is pointed to `brew upgrade claudible`.

Coming from 0.1.0-rc.1, which has no `upgrade` command, upgrade once by hand: `cargo install claudible --locked`, then quit and restart the menu-bar app (`claudible menubar`).

Up to 0.1.0-rc.4, `upgrade` said it restarted the menu-bar app but left the old one running. So after upgrading **from** a release candidate, run `claudible setup` once (press Return to keep each choice), or quit the app from its menu and start it again.

<a id="let-your-own-claude-set-it-up"></a>

## 🤖 Let your own Claude set it up

Paste one of these prompts into your own Claude Code session and let it do the work. Each one:

- runs `claudible` commands documented here (see [Commands](#commands)), plus a few read-only checks (`uname`, `which`, `ls`, `tail`, `say -v ?`) and, for installation, `cargo`, `git` and `brew`, which they ask your permission for;
- asks you before it installs anything with `brew`, and before anything destructive;
- shows you the before and after of the hooks in `~/.claude/settings.json` wherever hooks change.

**How `claudible setup` behaves when Claude runs it.** `setup` is interactive. When it is not attached to a terminal (which is how an agent's shell runs it), it leaves every optional or destructive step undone and keeps your current settings (the `say` voice on a fresh install). Concretely, it still installs the two hooks (with a backup at `settings.json.claudible-bak` if a `settings.json` already existed), but it does **not** remove other speaker hooks, does **not** download Kokoro, does **not** turn on the transcript archive, and does **not** enable the login item. That is why the prompts below use explicit commands (`claudible config set ...`, `claudible kokoro install`) for the optional steps. The prompts run `claudible setup </dev/null` so this behavior is deterministic whatever the agent's shell looks like. If you want the guided questions instead, run `claudible setup` yourself in a terminal.

If `claudible doctor` then reports that another speaker hook would double-read, the agent must stop and explain; fixing that needs your explicit consent (see prompt 5). Note that doctor's own fix line ("Run `claudible setup` and accept the removal") assumes a terminal, which an agent does not have.

### 1. Install and verify

```text
This will install claudible (it makes Claude Code speak its replies) and add two hooks to ~/.claude/settings.json: a Stop hook (claudible speak) and a UserPromptSubmit hook (claudible stop). Ask me before you install anything with brew and before anything destructive.

1. Show me the hooks section of ~/.claude/settings.json now (or say there is no file), so we have a "before".
2. Check I have an Apple Silicon Mac (uname -m should print arm64) and a Rust toolchain (cargo --version, Rust 1.95 or newer; that minimum comes from dependency declarations and has not been tested on 1.95 itself). If cargo is missing or older, stop and tell me to install a current toolchain from https://rustup.rs; do not install Rust without asking.
3. Warn me first: the install compiles ONNX Runtime bindings and the menu-bar crates and takes several minutes. Run it with a long timeout or in the background, and tell me while it runs. Try these in order and stop at the first that works:
   a. cargo install claudible
   b. cargo install --git https://github.com/Athreyas/claudible --tag v0.1.0
   c. With my OK: git clone https://github.com/Athreyas/claudible /tmp/claudible-src && cargo install --path /tmp/claudible-src
4. Run: claudible setup </dev/null
   It skips all four questions, keeps the current engine, and still installs the two hooks with a backup at ~/.claude/settings.json.claudible-bak (created only if a settings.json existed and no backup existed yet).
5. Show me the hooks section of ~/.claude/settings.json again as the "after", and point out the two new hooks.
6. Run: claudible doctor
   Report every line. Doctor exits non-zero if a check fails and prints a fix for each. If it flags another speaker hook that would double-read, STOP: do not remove anything yourself. Explain it to me and continue with prompt 5 below, which needs my explicit consent. (Doctor's fix line says to run claudible setup and accept the removal; that assumes a terminal, which you do not have.)
7. Run: claudible say-test
   Then ask me: "Did you hear a short spoken sample?" If I say no, check claudible config get engine, claudible unmute, my Mac's volume, and the end of ~/.local/state/claudible/claudible.log, then try again.
8. Tell me what you changed, and that the next finished Claude Code reply will be spoken (hooks may need a new Claude Code session to take effect).
```

### 2. Upgrade to the Kokoro voice

```text
This will switch claudible from the macOS system voice to the optional Kokoro voice: it downloads about 350 MB (a 326 MB model and a 28 MB voices file) from github.com, and changes the "engine" setting in ~/.config/claudible/config.toml. Ask me before you install anything with brew and before anything destructive.

1. Run: claudible config get engine   (tell me the current value, so we can switch back).
2. Check whether espeak-ng is installed: ls /opt/homebrew/bin/espeak-ng (do not rely on which: claudible also searches a few other folders, and claudible doctor reports the result after step 4). If it is missing, ask me before running: brew install espeak-ng
3. Ask me to confirm the 350 MB download, then run: claudible kokoro install
   The download takes a while: run it with a long timeout or in the background and tell me. If it times out, running it again is safe because the download resumes.
   Then: claudible kokoro status
4. Run: claudible config set engine kokoro
5. Run: claudible doctor (it checks that espeak-ng is found), then: claudible say-test
   Ask me whether I heard it.
6. Tell me the trade-off plainly: each reply is spoken by a short-lived process that loads the model every time, which took about 0.75 to 0.9 s in the maintainer's measurements on one Apple Silicon machine (dev/test build, warm file cache; it may differ on mine, and a first run after boot may be slower). If Kokoro ever fails, claudible falls back to the system voice and logs why.
7. Tell me how to go back: claudible config set engine say
```

### 3. Tune voice, speed, read mode and code notice

```text
This will change settings in ~/.config/claudible/config.toml (voice, speed, what is read, and the "code block skipped" notice). Nothing is installed. Ask me before anything destructive.

1. Run: claudible config   and show me the current values.
2. Ask me what I want, then apply it with claudible config set <key> <value>. The real keys and allowed values are:
   - engine: say | kokoro
   - voice: a voice name from "say -v ?" (for example Samantha), or none for the system default. Used by the say engine only.
   - speed: slow | normal | fast | faster
   - read_mode: final-answer | everything | summary
   - summary_sentences: a whole number from 1 to 255 (used by the summary read mode)
   - code_notice: true | false (say a short "code block skipped" cue where code was removed)
   - kokoro_voice: a Kokoro voice name, for example af_heart or am_adam (used by the kokoro engine)
   To list voices, run: claudible voices   (add --engine kokoro for Kokoro voices).
3. Run: claudible say-test after each change (or claudible say-test --voice "<name>" to try a voice first) and ask me whether it sounds right.
4. Finish with claudible config so I can see the final values.
```

### 4. Turn on the Markdown transcript archive (safely)

```text
This will turn on claudible's optional Markdown transcript archive: after each turn it saves the conversation as a Markdown file on disk. Ask me before anything destructive.

Warn me first, in plain words: transcripts may contain code, file contents and secrets that appeared in the conversation. They are never uploaded and never deleted by claudible, so I am responsible for where they live and for deleting them.

1. Ask me for a folder. It must be an absolute path (a leading ~/ is fine; relative paths are rejected). The default is ~/Documents/claudible/transcripts, and macOS may show a privacy prompt for my terminal app the first time files are written under ~/Documents.
2. Run: claudible config set archive_dir <that absolute path>
3. Run: claudible config set archive_enabled true
4. Run: claudible config   and show me the result.
5. After the next finished Claude Code reply, check the folder and show me ls -ld on it and ls -l on the files. claudible creates folders with mode 0700 and files with 0600 (owner only); tell me if what you see differs.
6. Tell me how to turn it off again: claudible config set archive_enabled false
```

### 5. Nothing is spoken, or replies are read twice

```text
This will diagnose why claudible is silent or reads replies twice. It only reads state at first; it changes something only after I say yes. Ask me before anything destructive.

1. Run: claudible doctor   and report every line, including the fix it prints for any failing check.
2. Check the mute flag: the file ~/.config/claudible/muted exists while muted (ls ~/.config/claudible/muted). The menu-bar icon has a slash through it in that state. If I am muted, ask me, then run: claudible unmute
3. Run: claudible say-test   and ask me whether I heard it.
4. Read the end of the log: tail -n 30 ~/.local/state/claudible/claudible.log   (hooks never print into Claude Code, so failures go there). If Kokoro is selected but espeak-ng or the model is missing, claudible falls back to the system voice; tell me.
5. Double reading: doctor reports "No other speakers that would double-read" as failed when an older speaker hook (such as an old script) is still in ~/.claude/settings.json. Show me that hook and its command. Do NOT remove it on your own. If I agree, I will run claudible setup in my own terminal and accept the removal question (a backup of settings.json from before claudible's first install is kept at settings.json.claudible-bak), or you may remove just that one hook entry after showing me the exact before and after and getting my explicit OK. (Doctor's own fix line assumes a terminal.)
6. Re-run claudible doctor and report the result.
```

### 6. Clean uninstall

```text
This will remove claudible's two hooks from ~/.claude/settings.json, plus the login item (if any), config, mute flag, log, last reply and speaker record, and stop any reading in progress. It leaves my other hooks alone. Ask me before anything destructive, and show me the before and after of the hooks in settings.json.

1. Run: claudible config get archive_dir   and tell me the folder now: uninstall deletes config.toml, and I will want to know where my transcripts are. Then show me the hooks section of ~/.claude/settings.json.
2. Ask me whether I also want the downloaded Kokoro models deleted. If yes, use: claudible uninstall --purge   Otherwise: claudible uninstall
3. Do NOT use --restore-backup unless I ask: it restores settings.json.claudible-bak instead of removing hooks. That backup is made only once, before claudible's first install, and uninstall never deletes it, so restoring it DISCARDS ALL changes made to settings.json since that first install, not just recent ones. If I ask for it, warn me about that first.
4. Show me the hooks section again, and confirm only the claudible hooks (claudible speak and claudible stop) are gone. Tell me that uninstall leaves settings.json.claudible-bak behind (I can delete it by hand if I want).
5. Transcripts I saved are never deleted by claudible; remind me of the folder from step 1 if the archive was on.
6. Remove the program itself only if I say so: cargo uninstall claudible
```

<a id="commands"></a>

## 🧰 Commands

| Command | What it does |
|---|---|
| `claudible setup` | Guided first-time setup (see above). Re-runnable. |
| `claudible speak` | The `Stop` hook. Reads the hook JSON on stdin, speaks the reply in a detached background process, and returns at once. |
| `claudible stop` | The `UserPromptSubmit` hook. Stops the reading in progress. |
| `claudible mute` / `unmute` / `toggle` | Change the mute flag. `mute` also stops the current reading. `toggle` prints `muted` or `unmuted`. |
| `claudible say-test [--voice <name>]` | Speak a short sample with the current config, or with another voice without changing the config. |
| `claudible voices [--engine say\|kokoro] [--all]` | List the voices you can choose; `*` marks the current one. |
| `claudible menubar` | Run the menu-bar app (a long-running process that blocks its terminal; optional for speech). |
| `claudible config` | Print all settings. |
| `claudible config get <key>` | Print one setting. |
| `claudible config set <key> <value>` | Change one setting. |
| `claudible kokoro install [--from <dir>]` | Download the Kokoro model (about 350 MB), or with `--from` install the two files from a folder you already have (checked by SHA-256). Then run `claudible config set engine kokoro` to use it. |
| `claudible upgrade [--check]` | Install the newest release over this one and restart the menu-bar app. `--check` only says whether one exists. |
| `claudible kokoro status` | Show whether the model is installed and where. |
| `claudible doctor` | Check hooks, engine, model, permissions and other speakers. Prints a fix for each problem and exits non-zero if any check fails. |
| `claudible uninstall [--purge] [--restore-backup]` | Remove hooks, login item and claudible's own files (see [Uninstall](#uninstall)). |

`claudible --help` and `claudible <command> --help` list the same options.

## ⚙️ Configuration

Settings live in `~/.config/claudible/config.toml` and are shared by the CLI and the menu bar. Change them with `claudible config set <key> <value>` or in the [settings window](#settings-window). Unknown keys in the file are ignored; a missing file means defaults.

<details>
<summary>All settings and allowed values</summary>

| Key | Default | Allowed values |
|---|---|---|
| `engine` | `say` | `say`, `kokoro` |
| `voice` | none (system default) | a voice name from `say -v ?` (for example `Samantha`), or `none` to reset. Used by the `say` engine. |
| `speed` | `normal` | `slow`, `normal`, `fast`, `faster` (about 160, 200, 240, 280 words per minute for `say`; 0.9, 1.1, 1.3, 1.5 for Kokoro) |
| `read_mode` | `final-answer` | `final-answer` (the last message that has text), `everything` (all assistant text since your last prompt), `summary` (the first few sentences of the final answer) |
| `summary_sentences` | `3` | a whole number from 1 to 255; used by `summary` |
| `code_notice` | `true` | `true`, `false`. Say a short "code block skipped" cue where code was removed. |
| `archive_enabled` | `false` | `true`, `false`. Write Markdown transcripts. |
| `archive_dir` | `~/Documents/claudible/transcripts` | an absolute path (a leading `~/` is expanded); relative paths are rejected |
| `kokoro_voice` | `af_heart` | a Kokoro voice name, for example `af_heart` or `am_adam` |
| `shortcut_stop` | `ctrl+alt+s` | a shortcut such as `cmd+shift+f5`, or `off` (see [Keyboard shortcuts](#keyboard-shortcuts)) |
| `shortcut_repeat` | `ctrl+alt+r` | same |
| `shortcut_mute` | `ctrl+alt+m` | same |
| `check_updates` | `true` | `true`, `false`. The menu-bar app checks crates.io for a newer version and offers it in the menu. |

</details>

<details>
<summary>Where files live</summary>

| What | Where |
|---|---|
| Settings | `~/.config/claudible/config.toml` |
| Mute flag (the file exists while muted) | `~/.config/claudible/muted` |
| Kokoro model files | `~/.local/share/claudible/models/` |
| Log, last reply, speaker pid | `~/.local/state/claudible/` (`claudible.log`, `last.txt`, `speaking.pid`) |
| Hooks and backup | `~/.claude/settings.json`, `~/.claude/settings.json.claudible-bak` |
| Login item | `~/Library/LaunchAgents/` (only if you enabled it) |
| Transcripts (opt-in) | `~/Documents/claudible/transcripts/<project>/<date>-<session>.md` by default |

If you set `CLAUDIBLE_HOME`, it replaces `~` for claudible's own files; `CLAUDE_HOME` replaces `~/.claude`. Both exist mainly for testing. If you moved Claude Code's folder with `CLAUDE_CONFIG_DIR`, claudible follows it, as long as it is set where you run `claudible setup`.

</details>

<a id="requirements-and-honest-limits"></a>

## 📋 Requirements and honest limits

- **Apple Silicon Macs only.** Intel Macs are not supported in v0.1: release builds are `aarch64-apple-darwin` only, and `claudible doctor` flags an unsupported CPU. Only macOS 15 and 26.7 on Apple Silicon have been tested. Apple Silicon Macs need macOS 11 or newer, which is also the default deployment target the Rust compiler uses for `aarch64-apple-darwin`, but whether claudible and its dependencies work on every version from 11 up has not been checked.
- **espeak-ng is required only for the Kokoro voice.** `claudible setup` offers to install it with Homebrew (`brew install espeak-ng`); without Homebrew, install that first from https://brew.sh. The default system voice needs nothing extra.
- **Kokoro needs a one-time download of about 350 MB** (a 326 MB model and a 28 MB voices file) from github.com. Files are checked against SHA-256 hashes pinned in the program.
- **Kokoro is slow to start.** Loading the model and producing the first audio took about 0.75 to 0.9 s in five runs on one Apple Silicon machine (dev/test build, warm file cache; warm runs about 0.42 to 0.47 s in the same test); your numbers will vary, and a first run after boot that reads the 326 MB model from disk may be slower. Because the Stop hook runs claudible in a short-lived process, that cost is paid on **every reply** while Kokoro is selected. A warm background process that keeps the model loaded is future work.
- **Kokoro runs on the CPU only** (ONNX Runtime with only the CPU execution provider; no GPU or Neural Engine acceleration is used).
- **The `say` voice is instant.** If Kokoro fails at run time, claudible falls back to `say` and logs why; it does not go silent.
- Speech starts after Claude Code finishes a reply, not while it is typing.
- **On a work Mac, your company can turn off your own hooks** (the managed setting `allowManagedHooksOnly`). claudible can't speak then, and it doesn't try to get around it: ask your administrator.
- **One reading at a time.** All Claude Code sessions share it: when a second session finishes, its reply replaces the one being read, and a new prompt in any session stops the reading.

<a id="privacy"></a>

## 🔒 Privacy

- No telemetry. No accounts. Your replies never leave your Mac.
- One thing uses the network on its own: the menu-bar app asks crates.io whether a newer version exists, about 20 seconds after it starts and then every 6 hours. It requests the public version list and sends nothing about you. Turn it off with `claudible config set check_updates false`.
- Two things use it when you ask: the Kokoro download (from github.com), and `claudible upgrade` (crates.io, then `cargo install`).
- Everything else runs locally: reading the transcript, cleaning the text, speech.
- **Transcripts may contain code and secrets.** The archive is opt-in and off by default. When on, folders are created with mode 0700 and files with 0600. Transcripts are never uploaded and never deleted by claudible.
- The text of the latest reply is kept in `~/.local/state/claudible/last.txt` so "Repeat Last Reply" works. It holds one reply, replaced each time, and `claudible uninstall` deletes it. The log keeps about 2 MB at most. State files (last reply, speaker pid, log) are created with mode 0600 inside a 0700 directory.
- The default archive location is under `~/Documents`, so macOS may show a privacy prompt for your terminal app the first time transcripts are saved. Allow it, or pick another folder with `claudible config set archive_dir /path`.

## ❓ Troubleshooting

<details>
<summary>Common problems and fixes</summary>

- **Run `claudible doctor` first.** It lists what is wrong and how to fix it.
- **Nothing is spoken.** Check you are not muted (run `claudible unmute`, or look for a slash through the menu-bar icon). Check `claudible doctor` shows both hooks installed. Try `claudible say-test`. Then read the log: `~/.local/state/claudible/claudible.log`. Hooks never print into Claude Code, so the log is where failures go. If Kokoro is selected but espeak-ng or the model is missing, claudible falls back to the system voice.
- **Replies are read twice.** An older speaker hook (such as a previous script) is still in `~/.claude/settings.json`. Re-run `claudible setup` and accept the removal, or remove it by hand. `claudible doctor` flags this.
- **A reading will not stop or you want silence now.** `claudible stop`, or `claudible mute` to also keep later replies quiet. This is the same flag as the menu's mute item.
- **No icon in the menu bar?** If your menu bar is full, macOS parks overflow status items off-screen (observed on macOS 26.7 with the icon placed far outside the visible display area). Quit or hide other menu-bar items or use a menu-bar manager. Speech and the hooks work without the icon; `claudible mute`, `unmute`, `toggle` and `stop` work from a terminal.
- **Kokoro download fails with `UnknownIssuer` or another certificate error.** Your network inspects HTTPS with its own root certificate (common at work). claudible trusts the certificates in the macOS keychain, like Safari, so this means that root is not trusted there; IT can install it. Or download the two files with curl and check them:

  ```sh
  mkdir -p ~/.local/share/claudible/models && cd ~/.local/share/claudible/models
  curl -fLO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx
  curl -fLO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin
  shasum -a 256 -c <<'EOF'
  7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5  kokoro-v1.0.onnx
  bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d  voices-v1.0.bin
  EOF
  claudible kokoro status
  ```

  Both lines must say `OK`. Already have the two files somewhere else (for example from an earlier Kokoro setup)? `claudible kokoro install --from <that folder>` checks their SHA-256 and copies them in. A proxy set in `HTTPS_PROXY` is used by `claudible kokoro install` run from a terminal.
- **Kokoro delay before each reply.** Expected, see the limits above. Switch back with `claudible config set engine say`.

</details>

<a id="uninstall"></a>

## 🧹 Uninstall

```sh
claudible uninstall
```

removes claudible's hooks from `~/.claude/settings.json` (only entries that run `claudible speak` or `claudible stop`), the login item, the config, mute flag, log, last reply and other state files. It stops any reading and quits the menu-bar app. It leaves your other hooks alone.

- `claudible uninstall --purge` also deletes the downloaded Kokoro models.
- `claudible uninstall --restore-backup` restores `settings.json.claudible-bak` instead of removing hooks. The backup is created only if none exists and is never deleted by `uninstall`, so it holds your settings as of the **first** install. **Restoring it discards all changes made to `settings.json` since that first install.**
- `uninstall` leaves `settings.json.claudible-bak` behind. Transcripts you saved are never deleted.
- Remove the program itself with `cargo uninstall claudible`.

## 🚧 Status

This is **v0.1.0**, the first full release.

Verified:

- Unit and integration tests (text cleaning against a corpus of sample replies, settings merge and removal, setup and uninstall flows, config, archive, doctor, menu model and actions).
- An acceptance script (`scripts/acceptance.sh`) that, in scratch directories with a fake `say`, checks that `setup` then `uninstall` leaves `settings.json` semantically identical, that mute and config work through the CLI, that code, paths and backticks are not spoken, that `stop` ends a reading, and the `doctor` exit codes.
- Phonemizer parity: with the real `espeak-ng`, the Kokoro token IDs match the reference implementation on 20 of 20 test sentences.
- Real Kokoro model synthesis runs and produces audio.
- CI (format, clippy, tests) runs on GitHub's Apple Silicon runners; the release workflow builds, packages and publishes the GitHub release.
- `cargo install` from crates.io builds and runs (checked for each release candidate in a clean install directory).
- A plain `cargo install` of this version builds on a clean Apple Silicon Mac, and a script went through the whole journey there: setup (twice), the login item through launchd, every menu and submenu with real clicks, the keyboard shortcuts, mute, stop, repeat, restarting after an upgrade, the Kokoro download (also failing, damaged and offline), and uninstall.

Not verified yet:

- Nobody has listened to the audio quality and compared it with the previous Python-based voice.
- The menu and the global keyboard shortcuts have been driven by a script on macOS 15, not yet by a person on macOS 26.
- How a directly downloaded binary behaves under Gatekeeper is unverified until release signing and notarization are set up. Release builds are signed and notarized only when the maintainer has configured the signing credentials; otherwise they are unsigned.
- The Homebrew formula and tap are untested, and the tap does not exist.
- The Kokoro timings come from the dev/test profile of one machine with a warm file cache; a first run after boot reading 326 MB from disk may be slower.
- The minimum Rust version (1.95) comes from dependency declarations and has not been tested on 1.95 itself.
- The signing and notarization path has never been exercised.
- Intel Macs and macOS versions other than 15 and 26.7 are untested.

## 📜 License

claudible is licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

The Kokoro voice uses `espeak-ng`, which is GPL-3.0-or-later. claudible runs it as a separate program and never links it. The Kokoro model is released under Apache-2.0 according to the [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx) project, from which claudible downloads it; see the upstream project for details (not independently verified). The license of the voices file was not checked separately.

## 🤝 Contributing, security and conduct

- [Contributing](CONTRIBUTING.md): how to build, test and send a change (issue and pull request templates are provided).
- [Security policy](SECURITY.md): how to report a vulnerability privately.
- [Code of conduct](CODE_OF_CONDUCT.md): Contributor Covenant 2.1.

See also the [release checklist](docs/RELEASING.md).
