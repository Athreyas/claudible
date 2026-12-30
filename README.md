<!--
  Images use absolute raw.githubusercontent.com URLs on the main branch, so
  they render on GitHub and crates.io once this branch is merged to main.
-->

<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Athreyas/sezit/main/docs/images/icon-dark.svg">
  <img src="https://raw.githubusercontent.com/Athreyas/sezit/main/docs/images/icon-light.svg" alt="" width="96">
</picture>

# Sezit

*SEZ-it, said just like "says it"*

**Claude Code does the work. Sezit tells you how it went.**

A small Mac menu-bar app that reads Claude Code's replies aloud,<br>
on any plan, with every word spoken on your own Mac.

[![crates.io](https://img.shields.io/crates/v/sezit)](https://crates.io/crates/sezit)
![Apple silicon Mac](https://img.shields.io/badge/Mac-Apple%20silicon-lightgrey)
![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)

</div>

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/sezit/main/docs/images/screen-to-voice.svg" alt="On the left, a Claude Code reply with a code block, a command and a link. On the right, what Sezit says: the sentences, with the code and the command left out." width="900">
</p>

You give Claude Code a job, look away, and miss the moment it finishes. Sezit
speaks the reply as soon as it's done, and leaves out what makes no sense by ear:
code, commands, file paths and tables. Start typing and it goes quiet.

> **Formerly Claudible.** The old name leaned too close to Claude's own, so the
> app is now Sezit. It's the same app, and the version numbers carry on from
> Claudible's test versions.

## Quick start

You need an Apple silicon Mac and [Rust](https://rustup.rs) 1.95 or newer.

```sh
cargo install sezit   # takes several minutes to build
sezit setup           # connects it to Claude Code, asks a few questions
sezit say-test        # you should hear a short sample
```

Ask Claude Code anything. The next reply is spoken.

**Would you rather have an app in Applications?** Until there's a download, build it:

```sh
git clone https://github.com/Athreyas/sezit && cd sezit
packaging/app.sh --install   # builds it, puts it in Applications, opens it
```

Press **Connect** in its window. It's the same program either way, with the same
menu and settings: [which one to pick](docs/guide.md#the-mac-app-or-cargo).

Would you rather not type? Claude Code can do it for you:
[copy a ready-made prompt](docs/claude-prompts.md).

## Doesn't Claude Code talk already?

For some people, in some places. Its
[voice calls](https://code.claude.com/docs/en/desktop#talk-to-claude-in-a-voice-call)
are in public beta on Pro, Max, Ultra and Team, in the desktop app, on the web and
in mobile cloud sessions. They are
[not available on Enterprise](https://code.claude.com/docs/en/feature-availability#availability-by-subscription-plan)
(checked December 29, 2026).

If you have them and want a conversation, use them. Sezit is for you if:

- **your work account has no voice.** Your company is on Enterprise, or reaches
  Claude through a cloud provider.
- **you live in the terminal.** Sezit works wherever Claude Code runs its
  hooks on your Mac.
- **you want to listen, not talk.** It reads finished replies and never uses your
  microphone.

It relies only on Claude Code's hooks, which work with every plan and provider. On
a managed Mac, your company can turn off hooks you add yourself. Sezit can't
speak then, and it doesn't try to get around it.

## What you get

- **Replies worth hearing.** Choose the final answer, everything since your
  prompt, or a short summary.
- **Silence when you want it.** Mute, stop or repeat from the menu bar, or from
  any app with ⌃⌥M, ⌃⌥S and ⌃⌥R. A new prompt stops the reading too.
- **Your Mac's voices, or more natural ones.** The built-in voices start at once
  with nothing to download. For a more human sound, add
  [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M), a free voice model that also
  runs on your Mac.
- **Every setting in one window.** Hear a voice before you pick it, press new
  keys for a shortcut, check for updates. The terminal can do it all too.
- **One reading at a time.** With several Claude Code sessions open, they never
  talk over each other.
- **Transcripts, if you want them.** Off by default. Turn them on to save each
  conversation as Markdown.
- **A clean way out.** `sezit uninstall` removes what setup added and leaves
  your other hooks alone.

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/sezit/main/docs/images/menu.svg" alt="Illustration of the Sezit menu-bar icon, its menu and its submenus" width="900">
</p>

## A more natural voice

```sh
sezit kokoro install             # one download, about 350 MB
sezit config set engine kokoro
sezit say-test
```

Or choose one under **Voice** in the menu or in Settings.

Kokoro needs a small program called espeak-ng. If it's missing or broken, Sezit
offers to have Homebrew install or repair it, in the terminal, the menu and
Settings. The menu and Settings list the natural voices once it works.

Kokoro loads for each reply, so it starts a little later than the built-in voices:
just under a second on the one Mac we timed. If it ever fails, you hear the
built-in voice instead of nothing.

## Private by design

- **Your replies stay on your Mac.** The text is cleaned and spoken there. There
  is no account and no telemetry.
- **It goes online on its own for one thing:** the menu-bar app asks crates.io
  whether there's a newer version, and sends nothing about you (the Mac app then
  asks GitHub whether that version has a download). Turn that off with
  `sezit config set check_updates false`.
- **It goes online when you ask** to download the Kokoro voice or to upgrade.
- **It keeps one reply on disk,** the latest, so that you can repeat it. Only your
  user account can read that file.

[Everything it stores, and where](docs/guide.md#where-files-live)

## Everyday commands

| Command | What it does |
|---|---|
| `sezit mute`, `unmute` | Go quiet, or speak again |
| `sezit stop` | Stop the current reading |
| `sezit voices` | List the voices you can choose |
| `sezit config` | Show your settings; `config set <key> <value>` changes one |
| `sezit doctor` | Find out why it's quiet, and offer to fix it |
| `sezit upgrade` | Install the newest version |
| `sezit uninstall` | Remove the hooks, the login item and the settings |

The [guide](docs/guide.md) covers every command, setting and shortcut, and what to
do when something isn't working.

## Good to know

- It runs on Apple silicon Macs only. It has been tested on macOS 15 and 26.
- **Nothing is read aloud?** Restart Claude Code sessions that were open before
  setup, then run `sezit doctor`. It says what became of the last reply, and
  whether your company's settings keep Claude Code from running Sezit.
- It speaks when a reply is finished, not while Claude Code is still writing.
- There is no Homebrew package yet.
- **Coming from Claudible?** Install Sezit and run `sezit setup`. It
  [moves everything over](docs/guide.md#moving-from-claudible).

The guide lists [what has been tested, and what hasn't](docs/guide.md#what-has-been-tested).

## Contributing

Bug reports and ideas are welcome. [Contributing](CONTRIBUTING.md) covers building
and testing, and the [security policy](SECURITY.md) says how to report a problem
privately. Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer.

The Kokoro voice uses `espeak-ng` (GPL-3.0-or-later), which Sezit runs as a
separate program and never links. Kokoro itself comes from
[kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx), which gives its license
as Apache-2.0.

Sezit is an independent project. It isn't made or endorsed by Anthropic.
