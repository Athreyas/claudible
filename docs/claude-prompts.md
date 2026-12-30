# Let your own Claude set it up

Paste one of these prompts into your own Claude Code session and let it do the work. Each one:

- runs `claudible` commands documented here (see [Commands](guide.md#commands)), plus a few read-only checks (`uname`, `which`, `ls`, `tail`, `say -v ?`) and, for installation, `cargo`, `git` and `brew`, which they ask your permission for;
- asks you before it installs anything with `brew`, and before anything destructive;
- shows you the before and after of the hooks in `~/.claude/settings.json` wherever hooks change.

**How `claudible setup` behaves when Claude runs it.** `setup` is interactive. When it is not attached to a terminal (which is how an agent's shell runs it), it leaves every optional or destructive step undone and keeps your current settings (the `say` voice on a fresh install). Concretely, it still installs the two hooks (with a backup at `settings.json.claudible-bak` if a `settings.json` already existed), but it does **not** remove other speaker hooks, does **not** download Kokoro, does **not** turn on the transcript archive, and does **not** enable the login item. That is why the prompts below use explicit commands (`claudible config set ...`, `claudible kokoro install`) for the optional steps. The prompts run `claudible setup </dev/null` so this behavior is deterministic whatever the agent's shell looks like. If you want the guided questions instead, run `claudible setup` yourself in a terminal.

If `claudible doctor` then reports that another speaker hook would double-read, the agent must stop and explain; fixing that needs your explicit consent (see prompt 5). Note that doctor's own fix line ("Run `claudible setup` and accept the removal") assumes a terminal, which an agent does not have.

## 1. Install and verify

```text
This will install claudible (it makes Claude Code speak its replies) and add two hooks to ~/.claude/settings.json: a Stop hook (claudible speak) and a UserPromptSubmit hook (claudible stop). Ask me before you install anything with brew and before anything destructive.

1. Show me the hooks section of ~/.claude/settings.json now (or say there is no file), so we have a "before".
2. Check I have an Apple Silicon Mac (uname -m should print arm64) and a Rust toolchain (cargo --version, Rust 1.95 or newer; that minimum comes from dependency declarations and has not been tested on 1.95 itself). If cargo is missing or older, stop and tell me to install a current toolchain from https://rustup.rs; do not install Rust without asking.
3. Warn me first: the install compiles ONNX Runtime bindings and the menu-bar crates and takes several minutes. Run it with a long timeout or in the background, and tell me while it runs. Try these in order and stop at the first that works:
   a. cargo install claudible
   b. cargo install --git https://github.com/Athreyas/claudible --tag v0.1.0
   c. With my OK: src=$(mktemp -d) && git clone https://github.com/Athreyas/claudible "$src" && cargo install --path "$src"
4. Run: claudible setup </dev/null
   It skips all four questions, keeps the current engine, and still installs the two hooks with a backup at ~/.claude/settings.json.claudible-bak (created only if a settings.json existed and no backup existed yet).
5. Show me the hooks section of ~/.claude/settings.json again as the "after", and point out the two new hooks.
6. Run: claudible doctor
   Report every line. Doctor exits non-zero if a check fails and prints a fix for each. If it flags another speaker hook that would double-read, STOP: do not remove anything yourself. Explain it to me and continue with prompt 5 below, which needs my explicit consent. (Doctor's fix line says to run claudible setup and accept the removal; that assumes a terminal, which you do not have.)
7. Run: claudible say-test
   Then ask me: "Did you hear a short spoken sample?" If I say no, check claudible config get engine, claudible unmute, my Mac's volume, and the end of ~/.local/state/claudible/claudible.log, then try again.
8. Tell me what you changed, and that the next finished Claude Code reply will be spoken (hooks may need a new Claude Code session to take effect).
```

## 2. Upgrade to the Kokoro voice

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

## 3. Tune voice, speed, read mode and code notice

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

## 4. Turn on the Markdown transcript archive (safely)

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

## 5. Nothing is spoken, or replies are read twice

```text
This will diagnose why claudible is silent or reads replies twice. It only reads state at first; it changes something only after I say yes. Ask me before anything destructive.

1. Run: claudible doctor   and report every line, including the fix it prints for any failing check.
2. Check the mute flag: the file ~/.config/claudible/muted exists while muted (ls ~/.config/claudible/muted). The menu-bar icon has a slash through it in that state. If I am muted, ask me, then run: claudible unmute
3. Run: claudible say-test   and ask me whether I heard it.
4. Read the end of the log: tail -n 30 ~/.local/state/claudible/claudible.log   (hooks never print into Claude Code, so failures go there). If Kokoro is selected but espeak-ng or the model is missing, claudible falls back to the system voice; tell me.
5. Double reading: doctor reports "No other speakers that would double-read" as failed when an older speaker hook (such as an old script) is still in ~/.claude/settings.json. Show me that hook and its command. Do NOT remove it on your own. If I agree, I will run claudible setup in my own terminal and accept the removal question (a backup of settings.json from before claudible's first install is kept at settings.json.claudible-bak), or you may remove just that one hook entry after showing me the exact before and after and getting my explicit OK. (Doctor's own fix line assumes a terminal.)
6. Re-run claudible doctor and report the result.
```

## 6. Clean uninstall

```text
This will remove claudible's two hooks from ~/.claude/settings.json, plus the login item (if any), config, mute flag, log, last reply and speaker record, and stop any reading in progress. It leaves my other hooks alone. Ask me before anything destructive, and show me the before and after of the hooks in settings.json.

1. Run: claudible config get archive_dir   and tell me the folder now: uninstall deletes config.toml, and I will want to know where my transcripts are. Then show me the hooks section of ~/.claude/settings.json.
2. Ask me whether I also want the downloaded Kokoro models deleted. If yes, use: claudible uninstall --purge   Otherwise: claudible uninstall
3. Do NOT use --restore-backup unless I ask: it restores settings.json.claudible-bak instead of removing hooks. That backup is made only once, before claudible's first install, and uninstall never deletes it, so restoring it DISCARDS ALL changes made to settings.json since that first install, not just recent ones. If I ask for it, warn me about that first.
4. Show me the hooks section again, and confirm only the claudible hooks (claudible speak and claudible stop) are gone. Tell me that uninstall leaves settings.json.claudible-bak behind (I can delete it by hand if I want).
5. Transcripts I saved are never deleted by claudible; remind me of the folder from step 1 if the archive was on.
6. Remove the program itself only if I say so: cargo uninstall claudible
```
