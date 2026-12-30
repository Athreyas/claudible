# Let your own Claude set it up

Paste one of these prompts into your own Claude Code session and let it do the work. Each one:

- runs `sezit` commands documented here (see [Commands](guide.md#commands)), plus a few read-only checks (`uname`, `which`, `ls`, `tail`, `say -v ?`) and, for installation, `cargo`, `git` and `brew`, which they ask your permission for;
- asks you before it installs anything with `brew`, and before anything destructive;
- shows you the before and after of the hooks in `~/.claude/settings.json` wherever hooks change.

**How `sezit setup` behaves when Claude runs it.** `setup` is interactive. When it is not attached to a terminal (which is how an agent's shell runs it), it leaves every optional or destructive step undone and keeps your current settings (the `say` voice on a fresh install). Concretely, it still installs the two hooks (with a backup at `settings.json.sezit-bak` if a `settings.json` already existed), but it does **not** remove other speaker hooks, does **not** download Kokoro, does **not** turn on the transcript archive, and does **not** enable the login item. That is why the prompts below use explicit commands (`sezit config set ...`, `sezit kokoro install`) for the optional steps. The prompts run `sezit setup </dev/null` so this behavior is deterministic whatever the agent's shell looks like. If you want the guided questions instead, run `sezit setup` yourself in a terminal.

If `sezit doctor` then reports that another speaker hook would double-read, the agent must stop and explain; fixing that needs your explicit consent (see prompt 5). Note that doctor's own fix line ("Run `sezit setup` and accept the removal") assumes a terminal, which an agent does not have.

## 1. Install and verify

```text
This will install sezit (it makes Claude Code speak its replies) and add two hooks to ~/.claude/settings.json: a Stop hook (sezit speak) and a UserPromptSubmit hook (sezit stop). Ask me before you install anything with brew and before anything destructive.

1. Show me the hooks section of ~/.claude/settings.json now (or say there is no file), so we have a "before".
2. Check I have an Apple Silicon Mac (uname -m should print arm64) and a Rust toolchain (cargo --version, Rust 1.95 or newer; that minimum comes from dependency declarations and has not been tested on 1.95 itself). If cargo is missing or older, stop and tell me to install a current toolchain from https://rustup.rs; do not install Rust without asking.
3. Warn me first: the install compiles ONNX Runtime bindings and the menu-bar crates and takes several minutes. Run it with a long timeout or in the background, and tell me while it runs. Try these in order and stop at the first that works:
   a. cargo install sezit
   b. cargo install --git https://github.com/Athreyas/sezit --tag v0.1.0
   c. With my OK: src=$(mktemp -d) && git clone https://github.com/Athreyas/sezit "$src" && cargo install --path "$src"
4. Run: sezit setup </dev/null
   It skips all four questions, keeps the current engine, and still installs the two hooks with a backup at ~/.claude/settings.json.sezit-bak (created only if a settings.json existed and no backup existed yet).
5. Show me the hooks section of ~/.claude/settings.json again as the "after", and point out the two new hooks.
6. Run: sezit doctor
   Report every line. Doctor exits non-zero if a check fails and prints a fix for each. If it flags another speaker hook that would double-read, STOP: do not remove anything yourself. Explain it to me and continue with prompt 5 below, which needs my explicit consent. (Doctor's fix line says to run sezit setup and accept the removal; that assumes a terminal, which you do not have.)
7. Run: sezit say-test
   Then ask me: "Did you hear a short spoken sample?" If I say no, check sezit config get engine, sezit unmute, my Mac's volume, and the end of ~/.local/state/sezit/sezit.log, then try again.
8. Tell me what you changed, and that the next finished Claude Code reply will be spoken (hooks may need a new Claude Code session to take effect).
```

## 2. Upgrade to the Kokoro voice

```text
This will switch sezit from the macOS system voice to the optional Kokoro voice: it downloads about 350 MB (a 326 MB model and a 28 MB voices file) from github.com, and changes the "engine" setting in ~/.config/sezit/config.toml. Ask me before you install anything with brew and before anything destructive.

1. Run: sezit config get engine   (tell me the current value, so we can switch back).
2. Tell me that Kokoro also needs a small program called espeak-ng. Step 5 checks it.
3. Ask me to confirm the 350 MB download, then run: sezit kokoro install
   The download takes a while: run it with a long timeout or in the background and tell me. If it times out, running it again is safe because the download resumes.
   Then: sezit kokoro status
4. Run: sezit config set engine kokoro
5. Run: sezit doctor (it tries espeak-ng on a word). If it says that espeak-ng is missing or doesn't work, ask me before you run the brew command it prints, then run sezit doctor again. Then: sezit say-test
   Ask me whether I heard it.
6. Tell me the trade-off plainly: each reply is spoken by a short-lived process that loads the model every time, which took about 0.75 to 0.9 s in the maintainer's measurements on one Apple Silicon machine (dev/test build, warm file cache; it may differ on mine, and a first run after boot may be slower). If Kokoro ever fails, sezit falls back to the system voice and logs why.
7. Tell me how to go back: sezit config set engine say
```

## 3. Tune voice, speed, read mode and code notice

```text
This will change settings in ~/.config/sezit/config.toml (voice, speed, what is read, and the "code block skipped" notice). Nothing is installed. Ask me before anything destructive.

1. Run: sezit config   and show me the current values.
2. Ask me what I want, then apply it with sezit config set <key> <value>. The real keys and allowed values are:
   - engine: say | kokoro
   - voice: a voice name from "say -v ?" (for example Samantha), or none for the system default. Used by the say engine only.
   - speed: slow | normal | fast | faster
   - read_mode: final-answer | everything | summary
   - summary_sentences: a whole number from 1 to 255 (used by the summary read mode)
   - code_notice: true | false (say a short "code block skipped" cue where code was removed)
   - kokoro_voice: a Kokoro voice name, for example af_heart or am_adam (used by the kokoro engine)
   To list voices, run: sezit voices   (add --engine kokoro for Kokoro voices).
3. Run: sezit say-test after each change (or sezit say-test --voice "<name>" to try a voice first) and ask me whether it sounds right.
4. Finish with sezit config so I can see the final values.
```

## 4. Turn on the Markdown transcript archive (safely)

```text
This will turn on sezit's optional Markdown transcript archive: after each turn it saves the conversation as a Markdown file on disk. Ask me before anything destructive.

Warn me first, in plain words: transcripts may contain code, file contents and secrets that appeared in the conversation. They are never uploaded and never deleted by sezit, so I am responsible for where they live and for deleting them.

1. Ask me for a folder. It must be an absolute path (a leading ~/ is fine; relative paths are rejected). The default is ~/Documents/sezit/transcripts, and macOS may show a privacy prompt for my terminal app the first time files are written under ~/Documents.
2. Run: sezit config set archive_dir <that absolute path>
3. Run: sezit config set archive_enabled true
4. Run: sezit config   and show me the result.
5. After the next finished Claude Code reply, check the folder and show me ls -ld on it and ls -l on the files. sezit creates folders with mode 0700 and files with 0600 (owner only); tell me if what you see differs.
6. Tell me how to turn it off again: sezit config set archive_enabled false
```

## 5. Nothing is spoken, or replies are read twice

```text
This will diagnose why sezit is silent or reads replies twice. It only reads state at first; it changes something only after I say yes. Ask me before anything destructive.

1. Run: sezit doctor   and report every line, including the fix it prints for any failing check.
2. Check the mute flag: the file ~/.config/sezit/muted exists while muted (ls ~/.config/sezit/muted). The menu-bar icon has a slash through it in that state. If I am muted, ask me, then run: sezit unmute
3. Run: sezit say-test   and ask me whether I heard it.
4. Read the end of the log: tail -n 30 ~/.local/state/sezit/sezit.log   (hooks never print into Claude Code, so failures go there). If Kokoro is selected but espeak-ng or the model is missing or broken, sezit falls back to the system voice; tell me. Doctor also says what became of the last reply, and whether settings of mine or my organization's keep Claude Code from running hooks. Never change an organization's settings.
5. Double reading: doctor reports "No other speakers that would double-read" as failed when an older speaker hook (such as an old script) is still in ~/.claude/settings.json. Show me that hook and its command. Do NOT remove it on your own. If I agree, I will run sezit setup in my own terminal and accept the removal question (a backup of settings.json from before sezit's first install is kept at settings.json.sezit-bak), or you may remove just that one hook entry after showing me the exact before and after and getting my explicit OK. (Doctor's own fix line assumes a terminal.)
6. Re-run sezit doctor and report the result.
```

## 6. Clean uninstall

```text
This will remove sezit's two hooks from ~/.claude/settings.json, plus the login item (if any), config, mute flag, log, last reply and speaker record, and stop any reading in progress. It leaves my other hooks alone. Ask me before anything destructive, and show me the before and after of the hooks in settings.json.

1. Run: sezit config get archive_dir   and tell me the folder now: uninstall deletes config.toml, and I will want to know where my transcripts are. Then show me the hooks section of ~/.claude/settings.json.
2. Ask me whether I also want the downloaded Kokoro models deleted. If yes, use: sezit uninstall --purge   Otherwise: sezit uninstall
3. Do NOT use --restore-backup unless I ask: it restores settings.json.sezit-bak instead of removing hooks. That backup is made only once, before sezit's first install, and uninstall never deletes it, so restoring it DISCARDS ALL changes made to settings.json since that first install, not just recent ones. If I ask for it, warn me about that first.
4. Show me the hooks section again, and confirm only the sezit hooks (sezit speak and sezit stop) are gone. Tell me that uninstall leaves settings.json.sezit-bak behind (I can delete it by hand if I want).
5. Transcripts I saved are never deleted by sezit; remind me of the folder from step 1 if the archive was on.
6. Remove the program itself only if I say so: cargo uninstall sezit
```
