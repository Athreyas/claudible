# Changelog

All notable changes to this project are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/).

## [0.2.0] - Unreleased

### Added

- A settings window, opened with Settings… in the menu. It is a native Mac window with five panes (General, Voice, Reading, Shortcuts and Updates) and covers every setting that so far needed `sezit config set`. It follows changes made in the menu or a terminal.
- Hear any voice before you choose it, with the Play button beside it.
- Change a keyboard shortcut by pressing the new keys. Keys that are already taken or that would get in the way of typing are refused, with the reason.
- Sezit as a Mac app. Open it like any other app, and it shows Settings until Claude Code is connected. When it's opened over a Claudible install, one button moves everything over. It carries espeak-ng, so the natural voices need no Homebrew. `packaging/app.sh` builds it, and its disk image, from this repository. There is no signed download yet.
- Connect Claude Code, check for problems, check for updates and uninstall, all without a terminal.
- General says whether the last reply was read aloud, and if not, why: muted, hooks switched off, blocked by your organization, or nothing from Claude Code yet.
- Voice always shows espeak-ng: whether it's installed, by whom, whether it works and how the last install from here went, with a button to install or repair it. The natural voices are listed once it works.
- General offers to connect only when Claude Code isn't connected to this copy. While it is, there's no button to press.
- When a natural voice can't be used, General says so, with a button to install or repair what is missing. The health check has a Fix button too.
- The app and the copy from cargo can take over from each other: hooks and the login item follow the one connected last. `docs/guide.md` says which to pick.
- The app follows `CLAUDE_CONFIG_DIR` from your shell, so it connects the settings folder that Claude Code uses.

## [0.1.0] - Unreleased

First full release: `cargo install sezit`, with no version to type.

**Claudible is now called Sezit**, because the old name leaned too close to Claude's own. It's the same project, and the version numbers carry on. The release candidates below were published as `claudible`, and they keep that name here.

### Changed

- The program, its package, its folders and its login item are called `sezit`. `sezit setup` moves a Claudible install over: hooks, settings, mute, the Kokoro voice, the login item and the settings backup. Transcripts stay where they are. See `docs/guide.md`. The variable `CLAUDIBLE_HOME` is now `SEZIT_HOME`.
- New menu-bar icons, one for speaking (a voice fanning out from a point) and one for muted. They are single-colour, so macOS draws them white or black to match the rest of the menu bar (they were colour emoji).
- Clicking the icon opens the menu, as in other menu-bar apps. (A left click used to toggle mute, and only a right click opened the menu.) Mute is the first item, and ⌃⌥M still works anywhere.
- The menu follows Apple's guidelines: title-style labels, related items grouped, items dimmed when they can't be used, ⌘Q to quit, and the standard About window.
- One Voice list instead of separate Voice and Engine submenus. Choosing a voice switches to its engine, and Play Sample is in the same place.
- Kokoro is switched on when its download finishes, not before, so a failed download leaves your voice alone.
- A new, much shorter README, which says who Sezit is for now that Claude Code has voice calls of its own on some plans. The details moved to `docs/guide.md`, and the prompts for Claude Code to `docs/claude-prompts.md`.
- The natural voices appear in the menu only once espeak-ng, which they need, is there and works. Until then the menu offers to install it, whichever voice you use. A natural voice you had chosen is kept for when it's back.
- Setup and the About window tell you how to say the name: SEZ-it, just like "says it".
- `sezit` on its own prints the help, and says to run `sezit setup` if you haven't yet. It used to print nothing.

### Fixed

- `sezit doctor` says why replies are quiet: what became of the last one, a Mac whose sound is off, and settings of yours or your organization's that keep Claude Code from running hooks.
- Saving a transcript no longer holds up the reading. macOS can ask before the first file goes into Documents, and nothing was read until someone answered.
- espeak-ng is tried, not only looked for. A broken one made Kokoro fall back or fail with no reason shown; now the first copy that works is used, wherever Homebrew, MacPorts or `PATH` keeps it, and setup, the menu and `sezit doctor` offer to install or repair it. If Homebrew is missing too, they say so.
- `sezit doctor` offers to fix what it finds, asking before each step.
- `sezit setup` puts right a settings file that an older version or an edit by hand left unreadable, or that names a voice that isn't there. It used to stop with an error. The other settings stay, and the old file is kept beside it.
- An update check for a package that isn't published yet is no longer logged as a failure every 15 minutes.
- The open menu no longer closes by itself when something changes, such as the download percentage.
- `sezit upgrade` restarts the menu-bar app. The release candidates said so, but left the old version running.
- Turning off Open at Login in the menu no longer quits the app and leaves the setting on.
- Short Summary no longer reads code aloud, and counts sentences after leaving code, commands and tables out.
- The reply read is always the one just finished. Claude Code writes its transcript in the background, so a quick reply could be missed or the previous one read again; sezit now uses the text Claude Code sends with the hook.
- Words joined by a slash, such as "read/write" and "CI/CD", are read instead of skipped.
- Two sessions finishing at the same moment no longer talk over each other.
- `sezit setup` run again keeps your answers as the defaults, "no" turns a feature off, a hand-started menu-bar app is replaced, and hooks that point to a copy of sezit that has moved are repaired. It checks `settings.json` before any download.
- `sezit doctor` reports a chosen system voice that is no longer on the Mac, an unreadable settings file, and hooks to a missing program. `sezit config set voice` refuses a name macOS doesn't list.
- `sezit kokoro install` finds and replaces a damaged model file, and two downloads can no longer run at once.
- `sezit uninstall` quits the menu-bar app and leaves no files of its own behind, apart from the settings backup, saved transcripts and (without `--purge`) the Kokoro voice.
- `sezit upgrade` exits with an error when it can't upgrade (a Homebrew or downloaded copy).
- The update check starts again after 15 minutes when it fails, such as while offline, and doesn't run at all if the settings file can't be read.
- The log no longer grows without limit.
- `CLAUDE_CONFIG_DIR` is honoured, for those who moved Claude Code's folder.

### Security

- `say`, `afplay` and `launchctl` are run by their full macOS paths, and Homebrew programs from Homebrew's own folders first. Folders in `PATH` that are relative are ignored, so a project folder can't supply a program that sezit then runs.
- Replies reach `say` through a pipe instead of its arguments, which other accounts on the same Mac could see while it spoke. Speech commands (`[[...]]`) in a reply are read as text.
- `sezit kokoro install --from` checks the copy it installs, not the original.
- Log files made by the menu-bar app are readable by you only, like the rest.

## [0.1.0-rc.4] - 2026-12-15

### Added

- espeak-ng from setup: choosing Kokoro offers `brew install espeak-ng` (with consent), as does `claudible kokoro install`. Without Homebrew, setup says how to get it.
- The menu shows "Install espeak-ng (Kokoro needs it)..." while Kokoro is selected and espeak-ng is missing, with progress and a retry.
- Update notice in the menu bar: it checks crates.io about 20 s after start and every 6 hours and shows "Update available: <version> – Install" at the top of the menu, which runs `claudible upgrade` (progress and retry shown in the menu). New setting `check_updates` (default `true`).

## [0.1.0-rc.3] - 2026-12-15

### Added

- A cleaner, colourful `setup`: a title, four numbered steps, ✓ and ! markers, a live download bar and a closing summary with next commands. Respects `NO_COLOR`; plain text when not in a terminal. The espeak-ng note appears only when espeak-ng is missing.
- `claudible upgrade` and the Kokoro download explain certificate failures and show a command that works (cargo, or curl with checksums).
- `claudible kokoro install --from <dir>`: install `kokoro-v1.0.onnx` and `voices-v1.0.bin` you already downloaded (checked against the pinned SHA-256, copied, the originals kept).

### Fixed

- The Kokoro download (and `claudible upgrade`) failed with `invalid peer certificate: UnknownIssuer` on networks that inspect HTTPS with their own root certificate, even when the Mac trusts it. Downloads now use the macOS keychain's trusted certificates, like Safari and curl, and honour `HTTPS_PROXY`. A certificate failure now explains the cause and points to a curl-and-checksum fallback in the README.

## [0.1.0-rc.2] - 2026-12-15

Second release candidate: `cargo install claudible --version 0.1.0-rc.2`.

### Added

- `claudible voices`: lists the voices for the current engine (or `--engine kokoro`), marks the current one; `--all` includes sound-effect and non-English voices.
- `claudible say-test --voice <name>`: hear a voice without changing the config.
- `claudible upgrade [--check]`: installs the newest release with `cargo install` and restarts a running menu-bar app; settings, hooks and the Kokoro model are kept. Network use only when run.
- Global keyboard shortcuts while the menu-bar app runs: stop (⌃⌥S), repeat last reply (⌃⌥R), mute/unmute (⌃⌥M). Configurable with `shortcut_stop`, `shortcut_repeat`, `shortcut_mute` (`off` disables). Shown beside the menu items.

### Changed

- The Voice submenu leaves out sound-effect voices (Bells, Bubbles, Zarvox...) and non-English Kokoro voices.
- Kokoro voices have readable names ("Heart (American woman)"), the most natural nine first and the rest under "More voices".

### Fixed

- After switching to the system voice, "Kokoro voice" in the Engine submenu could be greyed out with no way back, and "Download Kokoro voice..." seemed to do nothing (its only feedback was a notification, which macOS may hide). Kokoro is now always selectable; choosing it without the model starts the download. The menu shows "Downloading Kokoro voice... N%" and "Kokoro download failed - Try again", and each download request logs the model files and sizes it found.

- With Kokoro selected but not downloaded, the Voice submenu was an empty "No voices found". It now offers the download and previews the voices, and the tooltip says the system voice is used meanwhile.
- `setup` ends by pointing at `claudible voices` and the shortcuts.

## [0.1.0-rc.1] - 2026-12-14

First release candidate. It is published as a pre-release, so it installs only when asked for by version (`cargo install claudible --version 0.1.0-rc.1`).

### Added

- `claudible speak` Stop hook: reads the last reply aloud in a detached process, so Claude Code is never blocked.
- Text cleaning that skips fenced and indented code, command lines, inline code, file paths and tables, and reads links as their text.
- `claudible stop` (UserPromptSubmit hook) and interrupt-not-overlap: a new reply stops the one in progress.
- `claudible mute`, `unmute`, `toggle` and `say-test`.
- `claudible setup`: guided, re-runnable setup that merges two hooks into `~/.claude/settings.json` with a backup, offers removal of other speaker hooks, optional transcript archive and optional login item.
- `claudible uninstall` with `--purge` and `--restore-backup`.
- `claudible doctor` with a fix for every failing check.
- System voice engine (`say`) and an optional Kokoro engine (ONNX Runtime on CPU, `espeak-ng` run as a separate process), with fallback to `say` and a log line when Kokoro fails.
- `claudible kokoro install` and `status`: checked, resumable model download (the only network use).
- Menu-bar app (`claudible menubar`): mute, stop, repeat last reply, voice, speed, engine and read-mode pickers, code-notice and transcript toggles, test voice, start at login, doctor, about, quit.
- `claudible config` with get/set for engine, voice, speed, read mode, summary length, code notice, archive and Kokoro voice.
- Optional Markdown transcript archive (off by default; 0700 directories, 0600 files).
- Packaging: crates.io metadata, Homebrew formula template, GitHub Actions CI and release workflows, acceptance script.

### Known limitations

- Apple Silicon Macs only.
- Kokoro loads on every reply (hooks run in a short-lived process): about 0.75 to 0.9 s on one Apple Silicon machine (dev/test build, warm file cache). A first run after boot may be slower.
- No icon in the menu bar? If your menu bar is full, macOS parks overflow status items off-screen (observed on macOS 26.7 with the icon placed far outside the visible display area). Quit or hide other menu-bar items or use a menu-bar manager. Speech and the hooks work without the icon; `claudible mute`, `unmute`, `toggle` and `stop` work from a terminal.
- Only macOS 26.7 on Apple Silicon has been tested; other versions are unknown.
- Not yet exercised: the release workflow, the Homebrew formula and tap (which does not exist), installing from crates.io, and signing and notarization. CI (fmt, clippy, tests) runs green on `macos-15`.
- The minimum Rust version (1.95) comes from dependency declarations and has not been tested on 1.95 itself.
