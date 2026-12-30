<!--
  Images use absolute raw.githubusercontent.com URLs on the main branch, so
  they render on GitHub and crates.io once this branch is merged to main.
-->

<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/icon-dark.svg">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/icon-light.svg" alt="" width="96">
</picture>

# Claudible

**Claude Code does the work. Claudible tells you how it went.**

A small Mac menu-bar app that reads Claude Code's replies aloud,<br>
on any plan, with every word spoken on your own Mac.

[![crates.io](https://img.shields.io/crates/v/claudible)](https://crates.io/crates/claudible)
![Apple silicon Mac](https://img.shields.io/badge/Mac-Apple%20silicon-lightgrey)
![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)

</div>

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/screen-to-voice.svg" alt="On the left, a Claude Code reply with a code block, a command and a link. On the right, what Claudible says: the sentences, with the code and the command left out." width="900">
</p>

You give Claude Code a job, look away, and miss the moment it finishes. Claudible
speaks the reply as soon as it's done, and leaves out what makes no sense by ear:
code, commands, file paths and tables. Start typing and it goes quiet.

## Quick start

You need an Apple silicon Mac and [Rust](https://rustup.rs) 1.95 or newer.

```sh
cargo install claudible   # takes several minutes to build
claudible setup           # connects it to Claude Code, asks a few questions
claudible say-test        # you should hear a short sample
```

Ask Claude Code anything. The next reply is spoken.

Would you rather not type? Claude Code can do it for you:
[copy a ready-made prompt](docs/claude-prompts.md).

## Doesn't Claude Code talk already?

For some people, in some places. Its
[voice calls](https://code.claude.com/docs/en/desktop#talk-to-claude-in-a-voice-call)
are in public beta on Pro, Max, Ultra and Team, in the desktop app, on the web and
in mobile cloud sessions. They are
[not available on Enterprise](https://code.claude.com/docs/en/feature-availability#availability-by-subscription-plan)
(checked December 29, 2026).

If you have them and want a conversation, use them. Claudible is for you if:

- **your work account has no voice.** Your company is on Enterprise, or reaches
  Claude through a cloud provider.
- **you live in the terminal.** Claudible works wherever Claude Code runs its
  hooks on your Mac.
- **you want to listen, not talk.** It reads finished replies and never uses your
  microphone.

It relies only on Claude Code's hooks, which work with every plan and provider. On
a managed Mac, your company can turn off hooks you add yourself. Claudible can't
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
- **One reading at a time.** With several Claude Code sessions open, they never
  talk over each other.
- **Transcripts, if you want them.** Off by default. Turn them on to save each
  conversation as Markdown.
- **A clean way out.** `claudible uninstall` removes what setup added and leaves
  your other hooks alone.

<p align="center">
  <img src="https://raw.githubusercontent.com/Athreyas/claudible/main/docs/images/menu.svg" alt="Illustration of the Claudible menu-bar icon, its menu and its submenus" width="900">
</p>

## A more natural voice

```sh
brew install espeak-ng               # turns text into sounds for Kokoro
claudible kokoro install             # one download, about 350 MB
claudible config set engine kokoro
claudible say-test
```

You can also choose one under **Voice** in the menu, which offers the download.
Kokoro loads for each reply, so it starts a little later than the built-in voices:
just under a second on the one Mac we timed. If it ever fails, you hear the
built-in voice instead of nothing.

## Private by design

- **Your replies stay on your Mac.** The text is cleaned and spoken there. There
  is no account and no telemetry.
- **It goes online on its own for one thing:** the menu-bar app asks crates.io
  whether there's a newer version, and sends nothing about you. Turn that off with
  `claudible config set check_updates false`.
- **It goes online when you ask** to download the Kokoro voice or to upgrade.
- **It keeps one reply on disk,** the latest, so that you can repeat it. Only your
  user account can read that file.

[Everything it stores, and where](docs/guide.md#where-files-live)

## Everyday commands

| Command | What it does |
|---|---|
| `claudible mute`, `unmute` | Go quiet, or speak again |
| `claudible stop` | Stop the current reading |
| `claudible voices` | List the voices you can choose |
| `claudible config` | Show your settings; `config set <key> <value>` changes one |
| `claudible doctor` | Find what's wrong and say how to fix it |
| `claudible upgrade` | Install the newest version |
| `claudible uninstall` | Remove the hooks, the login item and the settings |

The [guide](docs/guide.md) covers every command, setting and shortcut, and what to
do when something isn't working.

## Good to know

- It runs on Apple silicon Macs only. It has been tested on macOS 15 and 26.
- It speaks when a reply is finished, not while Claude Code is still writing.
- There is no Homebrew package yet.
- **Coming from a release candidate?** Run `claudible setup` once after upgrading,
  and press Return to keep each choice. This starts the new menu-bar app.

The guide lists [what has been tested, and what hasn't](docs/guide.md#what-has-been-tested).

## Contributing

Bug reports and ideas are welcome. [Contributing](CONTRIBUTING.md) covers building
and testing, and the [security policy](SECURITY.md) says how to report a problem
privately. Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer.

The Kokoro voice uses `espeak-ng` (GPL-3.0-or-later), which Claudible runs as a
separate program and never links. Kokoro itself comes from
[kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx), which gives its license
as Apache-2.0.

Claudible is an independent project. It isn't made or endorsed by Anthropic.
