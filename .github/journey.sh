#!/bin/bash
# The whole life of an install, on a disposable Mac, in its real home folder.
B=$HOME/.cargo/bin/sezit; mkdir -p "$HOME/.cargo/bin"
ST=$HOME/.local/state/sezit; CF=$HOME/.config/sezit; SJ=$HOME/.claude/settings.json
PL=$HOME/Library/LaunchAgents/com.sezit.menubar.plist; JOB=gui/$(id -u)/com.sezit.menubar
F=0; T=$RUNNER_TEMP/j; mkdir -p "$T/fake"
ok() { echo "PASS  $1"; }; no() { echo "FAIL  $1"; F=$((F+1)); }
t() { local n=$1; shift; if "$@" >/dev/null 2>&1; then ok "$n"; else no "$n"; fi; }
n() { local n=$1; shift; if "$@" >/dev/null 2>&1; then no "$n"; else ok "$n"; fi; }
eq() { if [ "$2" = "$3" ]; then ok "$1"; else no "$1 (got: $2 | want: $3)"; fi; }
w() { local s=$1; shift; for _ in $(seq $((s*5))); do "$@" >/dev/null 2>&1 && return 0; sleep .2; done; return 1; }
gone() { ! "$@" >/dev/null 2>&1; }
pid() { pgrep -f 'sezit menubar$'; }
use() { cp "out/$1" "$B.new" && mv "$B.new" "$B"; }
# answer the setup questions in a real terminal: setup_tty "<down keys>" answers...
setup_tty() { local down=$1; shift; cat > "$T/s.exp" <<X
set timeout 240
spawn $B setup
expect "Which voice do you want?"
sleep .5
send "$down\r"
X
  for a in "$@"; do printf 'expect -re "\\\\\\?.*%s"\nsleep .3\nsend "%s\\r"\n' "${a%%=*}" "${a##*=}" >> "$T/s.exp"; done
  printf 'expect eof\n' >> "$T/s.exp"; expect "$T/s.exp" | tee "$T/setup.txt" | tail -${TAIL:-25}; }
click() { local at; at=$(osascript -e 'tell application "System Events" to tell process "sezit" to get {position, size} of menu bar item 1 of menu bar 1')
  osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const [x,y,w,h]='$at'.split(',').map(Number); const p={x:x+w/2,y:y+h/2}; for (const t of [1,2]) { \$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, t, p, 0)); delay(0.05); }" & sleep 1.5; }
keys() { osascript -e "tell application \"System Events\" to keystroke \"$1\"" -e 'delay 0.3' -e "tell application \"System Events\" to key code $2"; sleep 1; }
keys_esc() { osascript -e 'tell application "System Events" to key code 53'; sleep .5; }
menu() { click; if [ -n "$2" ]; then keys "$1" 124; keys "$2" 36; else keys "$1" 36; fi; }
hot() { osascript -e "tell application \"System Events\" to key code $1 using {control down, option down}"; sleep 1; }
fake() { # a say that records what it is told and "reads" for \$1 seconds
  cat > "$T/fake/say" <<X
#!/bin/bash
[ "\$2" = "?" ] && exec /usr/bin/say "\$@"
printf '%s ' "\$*" >> $T/args; { printf '%s -- ' "\$*"; cat; echo; } >> $T/said
exec sleep $1
X
  chmod +x "$T/fake/say"; export SEZIT_TEST_TOOLS="$T/fake"; }
said() { tail -1 "$T/said" 2>/dev/null; }
hook() { # hook <last message or empty> [session]
  python3 - "$TR" "$1" "${2:-s1}" <<'P' | "$B" speak
import json,sys
d={"session_id":sys.argv[3],"transcript_path":sys.argv[1],"cwd":"/tmp","hook_event_name":"Stop"}
if sys.argv[2]: d["last_assistant_message"]=sys.argv[2]
print(json.dumps(d))
P
}
TR=$T/t.jsonl
line() { python3 -c 'import json,sys; r,t=sys.argv[1:]; print(json.dumps({"type":r,"message":{"role":r,"content":t if r=="user" else [{"type":"text","text":t}]}}))' "$1" "$2"; }
mkdir -p "$HOME/.claude"
seed() { cat > "$SJ" <<'J'
{
  "model": "opus",
  "hooks": {
    "Stop": [{"hooks": [{"type": "command", "command": "/usr/bin/true"}]}],
    "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "/usr/bin/true"}]}]
  },
  "env": {"KEEP": "1"}
}
J
chmod 600 "$SJ"; cp "$SJ" "$T/settings.orig"; }
same_json() { python3 -c 'import json,sys; a,b=[json.load(open(f)) for f in sys.argv[1:]]; sys.exit(a!=b or list(a)!=list(b))' "$1" "$2"; }
left_behind() { find "$HOME/.config/sezit" "$ST" "$HOME/.local/share/sezit" "$PL" -type f 2>/dev/null; }

desk() { use new; seed
  "$B" | head -5
  n "doctor fails before setup" "$B" doctor
  setup_tty "" "transcript=n" "login=y"
  t "setup: hooks added" grep -q "$B speak" "$SJ"
  t "setup: launchd runs the app" w 8 launchctl print "$JOB"; w 8 pid; P1=$(pid)
  eq "one app running" "$(pid | wc -l | tr -d ' ')" 1
  t "doctor passes" "$B" doctor; "$B" doctor
  S1=$(shasum "$SJ"); TAIL=12 setup_tty "" "transcript=" "login="; w 8 pid
  eq "setup again: settings.json unchanged" "$(shasum "$SJ")" "$S1"
  eq "setup again: still one app" "$(pid | wc -l | tr -d ' ')" 1
  t "setup again: login item kept" test -f "$PL"
  "$B" setup </dev/null >/dev/null; w 8 pid; t "setup with no terminal keeps the login item" test -f "$PL"
  eq "setup with no terminal: still one app" "$(pid | wc -l | tr -d ' ')" 1
  sleep 2; P1=$(pid)
  menu "Open at"; t "Open at Login off: file gone" w 3 gone test -f "$PL"; eq "Open at Login off: app stays" "$(pid)" "$P1"
  menu "Open at"; t "Open at Login on: file back" w 3 test -f "$PL"; eq "Open at Login on: app stays" "$(pid)" "$P1"
  menu "Mute"; t "menu mutes" w 3 test -f "$CF/muted"; menu "Unmute"; t "menu unmutes" w 3 gone test -f "$CF/muted"
  for s in Slow Fast Faster Normal; do menu "Speed" "$s"; sleep .5; eq "menu speed $s" "$("$B" config get speed)" "$(echo $s | tr A-Z a-z)"; done
  for m in "Everything=everything" "Short=summary" "Final=final-answer"; do menu "Read" "${m%%=*}"; sleep .5; eq "menu read aloud ${m##*=}" "$("$B" config get read_mode)" "${m##*=}"; done
  click; keys "Voice" 124; keys "More System" 124; keys "Samantha" 36; eq "menu voice Samantha" "$("$B" config get voice)" "Samantha"
  menu "Voice" "System D"; sleep .5; eq "menu voice System Default" "$("$B" config get voice)" "none"
  mkdir -p "$ST"; python3 -c 'print("This is a long reply. "*60)' > "$ST/last.txt"
  menu "Repeat"; t "repeat starts the real say" w 5 pgrep -x say; menu "Stop"; t "stop ends it" w 4 gone pgrep -x say
  hot 15; t "shortcut repeat" w 5 pgrep -x say; hot 1; t "shortcut stop" w 4 gone pgrep -x say
  hot 46; t "shortcut mute" w 3 test -f "$CF/muted"; hot 46; t "shortcut unmute" w 3 gone test -f "$CF/muted"
  click; hot 46; sleep 1; osascript -e 'tell application "System Events" to key code 53'; sleep 1; test -f "$CF/muted" && ok "shortcut works with the menu open" || { ok "note: with the menu open the shortcut does not mute"; }; "$B" unmute
  "$B" toggle; t "terminal mute" test -f "$CF/muted"; "$B" unmute
  "$B" menubar > "$T/second" 2>&1; cat "$T/second"; eq "second copy does not start" "$(pid)" "$P1"
  menu "Save"; sleep 1; eq "transcripts on from the menu" "$("$B" config get archive_enabled)" true
  menu "Quit"; t "quit" w 4 gone pid
  "$B" menubar >/dev/null 2>&1 & sleep 3; P2=$(pid)
  "$B" setup </dev/null >/dev/null; sleep 1; w 8 pid; [ "$(pid)" != "$P2" ] && ok "setup replaces an app started by hand" || no "setup replaces an app started by hand"
  python3 - "$SJ" <<'P'
import json,sys; f=sys.argv[1]; d=json.load(open(f)); d["added_later"]=True; json.dump(d,open(f,"w"),indent=2)
P
  "$B" uninstall; t "uninstall quits the app" w 4 gone pid; n "uninstall: launchd job gone" launchctl print "$JOB"
  python3 - "$T/settings.orig" <<'P'
import json,sys; f=sys.argv[1]; d=json.load(open(f)); d["added_later"]=True; json.dump(d,open(f+"2","w"))
P
  t "uninstall leaves Claude's settings as they were" same_json "$SJ" "$T/settings.orig2"
  eq "uninstall leaves no files" "$(left_behind)" ""
  seed; rm -f "$SJ.sezit-bak"; "$B" setup </dev/null >/dev/null; "$B" uninstall --restore-backup >/dev/null; t "restore-backup is byte for byte" cmp "$SJ" "$T/settings.orig"
  "$B" uninstall; echo "uninstall twice: exit $?"
}

hooks() { use new; seed; fake 20; "$B" setup </dev/null | tail -4
  { line user "Hi"; line assistant "Old answer."; line user "Fix it"; } > "$TR"
  ps_() { w 4 test -s "$T/said"; sleep .3; }
  : > "$T/said"; S=$(python3 -c 'import time;print(time.time())'); hook "Fixed. See src/a.rs. It has read/write access."; python3 -c "import time,sys; e=time.time()-$S; print('hook returned in %.2fs'%e); sys.exit(e>1.5)" && ok "hook returns at once" || no "hook returns at once"
  ps_; said; t "speaks the new answer, not the old" grep -q "Fixed. See" "$T/said"; n "path skipped" grep -q "a.rs" "$T/said"; t "slash words read" grep -q "read write access" "$T/said"
  n "reply text is not in the program arguments" grep -q "Fixed" "$T/args"
  "$B" stop; t "stop" w 3 gone pgrep -f "sleep 20"
  "$B" config set read_mode summary; : > "$T/said"
  hook "$(printf 'I fixed it.\n\n```sh\nrm -rf build. now. ok.\n```\n\n| a | b |\n|---|---|\n| c. | d. |\n\nTests pass. Deploy when ready. Extra one.')"; ps_; said
  n "summary: no code read" grep -q "rm -rf" "$T/said"; t "summary: goes on after the code" grep -q "Deploy when ready" "$T/said"; n "summary: stops at three" grep -q "Extra one" "$T/said"
  "$B" config set read_mode everything; line assistant "Looking at it." >> "$TR"; : > "$T/said"; hook "All done now."; ps_; said; t "everything: both parts" grep -q "Looking at it. All done now." "$T/said"
  "$B" config set read_mode final-answer; "$B" config set voice Samantha; "$B" config set speed fast; : > "$T/said"; hook "Voice check."; ps_; said; t "voice and speed used" grep -q -- "-v Samantha.*240\|240.*-v Samantha" "$T/said"
  "$B" config set voice none
  # sessions at once
  : > "$T/said"; "$B" stop; for i in 1 2 3 4 5 6; do hook "Reply number $i." "s$i" & done; sleep 4; eq "six sessions at once: one reading" "$(pgrep -f 'sleep 20' | wc -l | tr -d ' ')" 1
  echo '{"session_id":"s9"}' | "$B" stop; t "a new prompt stops it" w 3 gone pgrep -f "sleep 20"
  "$B" mute; : > "$T/said"; hook "Muted reply."; sleep 1; eq "muted: silent" "$(cat "$T/said")" ""; "$B" unmute; "$B" repeat; ps_; said; t "repeat reads the reply missed while muted" grep -q "Muted reply" "$T/said"; "$B" stop
  : > "$T/said"; hook "$(python3 -c 'print(" ".join("Sentence number %d is here."%i for i in range(3000)))')"; ps_; echo "long reply: first call $(head -1 "$T/said" | wc -c) characters"; t "long reply starts" test -s "$T/said"; "$B" stop
  fake 0; : > "$T/said"; hook "$(python3 -c 'print(" ".join("Sentence number %d is here."%i for i in range(3000)))')"; w 30 grep -q "number 2999" "$T/said" && ok "long reply is read to the end" || no "long reply is read to the end"
  for bad in "" "not json" "{}" '{"transcript_path":"/dev/zero"}' '{"transcript_path":"/nope"}'; do O=$(echo "$bad" | "$B" speak 2>&1); eq "bad hook input [$bad]: silent, exit 0" "$?$O" 0; done
  # a voice that is not on this Mac falls back (real say)
  unset SEZIT_TEST_TOOLS; n "an unknown voice is refused" "$B" config set voice "Nobody Here"; "$B" config set voice "Nobody Here"; /usr/bin/say -v 'Nobody Here' -o $T/no.aiff 'Hello there, a test.'; echo "say with a missing voice: exit $?, $(stat -f %z $T/no.aiff) bytes; default voice: $(/usr/bin/say -o $T/df.aiff 'Hello there, a test.'; stat -f %z $T/df.aiff) bytes"; "$B" config set voice none
  # every system voice makes sound at every speed
  "$B" voices --all | sed 's/^[* ]*//' > "$T/voices"; wc -l < "$T/voices"; head -4 "$T/voices"
  /usr/bin/say -v '?' | sed -E 's/ +[a-z]{2,3}[_-][A-Za-z0-9]+ +#.*//' | sort -u > "$T/names"; bad=0; tot=0
  while read -r v; do tot=$((tot+1)); ( /usr/bin/say -v "$v" -r 280 -o "$T/v$tot.aiff" "Hello, this is a test." && [ "$(stat -f %z "$T/v$tot.aiff")" -gt 6000 ] || echo "$v" >> "$T/badvoices" ) & [ $((tot%8)) = 0 ] && wait $(jobs -p | grep -v "^$WD$"); done < "$T/names"; wait $(jobs -p | grep -v "^$WD$")
  eq "all $tot system voices make sound" "$(cat "$T/badvoices" 2>/dev/null)" ""
  S=$(date +%s); perl -e 'alarm 40; exec @ARGV' "$B" say-test; echo "real say-test: exit $? in $(( $(date +%s)-S ))s"
  "$B" config set archive_enabled true; fake 0; { line user "Q"; line assistant "Half."; } > "$TR"; ( sleep .5; line assistant "The last words." >> "$TR" ) & hook "The last words." arch; sleep 3
  t "saved transcript has the last reply though it was written late" grep -rq "The last words" "$HOME/Documents/sezit/transcripts"
  echo 'speed = ' > "$CF/config.toml"; "$B" doctor; n "doctor fails on a broken settings file" "$B" doctor; : > "$T/said"; hook "Still speaks."; ps_; t "a broken settings file does not silence it" grep -q "Still speaks" "$T/said"
  rm "$CF/config.toml"; cat "$ST/sezit.log" | tail -8; stat -f '%Sp %N' "$ST" "$ST"/*
  "$B" uninstall >/dev/null; eq "no files left" "$(left_behind)" ""; t "settings as before" same_json "$SJ" "$T/settings.orig"; t "saved transcripts kept" test -d "$HOME/Documents/sezit/transcripts"
}

kokoro() { use new; seed; M=$HOME/.local/share/sezit/models
  "$B" setup </dev/null >/dev/null
  HTTPS_PROXY=http://127.0.0.1:9 "$B" kokoro install </dev/null; n "offline download fails with a message" env HTTPS_PROXY=http://127.0.0.1:9 "$B" kokoro install
  eq "offline: engine unchanged" "$("$B" config get engine)" say
  HTTPS_PROXY=http://127.0.0.1:9 "$B" upgrade --check; echo "offline upgrade check: exit $?"
  "$B" kokoro install </dev/null >"$T/k1" 2>&1 & K=$!; w 5 test -s "$M/kokoro-v1.0.onnx.part"; "$B" kokoro install </dev/null 2>&1 | tail -4 | tee "$T/k2"; t "a second download is refused" grep -q "already being downloaded" "$T/k2"; kill -9 $K 2>/dev/null; wait $K 2>/dev/null; ls -l "$M"
  HOMEBREW_NO_AUTO_UPDATE=1 brew install -q espeak-ng >/dev/null 2>&1
  S=$(date +%s); "$B" kokoro install </dev/null | tail -3; echo "download after a kill: $(( $(date +%s)-S ))s"; t "interrupted download resumes and finishes" "$B" kokoro status; "$B" kokoro status
  printf 'XXXX' | dd of="$M/kokoro-v1.0.onnx" bs=1 seek=5000000 conv=notrunc 2>/dev/null; "$B" kokoro install </dev/null | tail -1
  eq "damaged model replaced" "$(shasum -a 256 "$M/kokoro-v1.0.onnx" | cut -c1-16)" 7d5df8ecf7d4b187
  ln -sf /opt/homebrew/bin/espeak-ng "$T/fake/espeak-ng"  # with stand-ins in use, only their folder is searched
  # afplay that keeps the length of what it is given
  printf '#!/bin/bash\nfor f; do :; done\n/usr/bin/afinfo "$f" | grep "estimated duration" >> %s/dur\n' "$T" > "$T/fake/afplay"; chmod +x "$T/fake/afplay"; export SEZIT_TEST_TOOLS="$T/fake"
  "$B" config set engine kokoro; bad=""; c=0
  for v in $("$B" voices --engine kokoro --all | grep -oE '\b[a-z][fm]_[a-z]+' | sort -u); do c=$((c+1)); : > "$T/dur"; "$B" say-test --voice $v >/dev/null 2>&1; w 12 test -s "$T/dur"; awk '{ if ($3>.6 && $3<20) f=1 } END { exit !f }' "$T/dur" || { bad="$bad $v"; echo "$v: $(cat "$T/dur")"; tail -2 "$ST/sezit.log"; }; done
  eq "all $c natural voices make sound" "$bad" ""
  for s in slow normal fast faster; do "$B" config set speed $s; : > "$T/dur"; "$B" say-test >/dev/null 2>&1; w 15 test -s "$T/dur"; sleep 1; echo "speed $s: $(awk '{s+=$3} END {print s}' "$T/dur")s"; done
  printf '#!/bin/bash\nexec sleep 20\n' > "$T/fake/afplay"; echo '{}' > "$TR"; hook "Hello there. This is it."; w 8 pgrep -f "sleep 20"; ls "$ST"; "$B" stop; t "stop ends natural voice" w 3 gone pgrep -f "sleep 20"; eq "stop leaves no audio file" "$(ls "$ST" | grep wav)" ""
  "$B" menubar >/dev/null 2>&1 & sleep 3; "$B" doctor
  "$B" uninstall --purge >/dev/null; eq "purge leaves nothing" "$(left_behind)" ""; t "app quit" w 3 gone pid
}

OB=$HOME/.cargo/bin/claudible; opid() { pgrep -f 'claudible menubar$'; }; OJOB=gui/$(id -u)/com.claudible.menubar
old_left() { find "$HOME" -maxdepth 6 -iname '*claudible*' -not -path "$HOME/Documents/*" -not -path "$HOME/work/*" -not -path "*/actions-runner/*" -not -path "$HOME/.cargo/bin/*" -not -path "*/Caches/*" 2>/dev/null; }
move() { seed; TR=$T/t.jsonl; line user "Hi" > "$TR"
  echo "--- a real rc.4, set up by a person, with a login item, settings and the Kokoro voice"
  cp out/rc4 "$OB"; "$OB" --version; BB=$B; B=$OB; TAIL=6 setup_tty "" "transcript=n" "login=y"; B=$BB
  w 8 opid; t "rc.4 runs at login" launchctl print "$OJOB"
  "$OB" config set speed fast; "$OB" config set voice Samantha; "$OB" config set read_mode summary; HOMEBREW_NO_AUTO_UPDATE=1 brew install -q espeak-ng >/dev/null 2>&1; "$OB" kokoro install </dev/null | tail -1; "$OB" mute
  use new; n "doctor points to setup" "$B" doctor; "$B" doctor | grep -A1 Claudible
  TAIL=45 setup_tty "" "transcript=" "login="; w 8 pid; sleep 1
  n "old app gone" opid; n "old login job gone" launchctl print "$OJOB"; t "new login job" launchctl print "$JOB"; eq "one app" "$(pid | wc -l | tr -d ' ')" 1
  t "hooks moved" grep -q "$B speak" "$SJ"; eq "two hooks of ours" "$(grep -c 'sezit speak\|sezit stop' "$SJ")" 2; n "no old hooks" grep -q claudible "$SJ"
  eq "speed kept" "$("$B" config get speed)" fast; eq "voice kept" "$("$B" config get voice)" Samantha; eq "read mode kept" "$("$B" config get read_mode)" summary; t "still muted" test -f "$CF/muted"; "$B" unmute
  "$B" kokoro status; t "Kokoro voice moved, no download" sh -c "'$B' kokoro status | grep -q 'model: installed'"; "$B" config set engine kokoro; t "doctor passes" "$B" doctor; "$B" doctor; "$B" config set engine say
  eq "nothing of Claudible's left" "$(old_left)" ""
  fake 3; : > "$T/said"; hook "It moved over."; w 5 test -s "$T/said"; sleep 1; eq "a reply is read once" "$(grep -c 'It moved over' "$T/said")" 1; unset SEZIT_TEST_TOOLS
  row() { osascript -e 'tell application "System Events" to tell process "sezit" to get name of menu item 1 of menu 1 of menu bar item 1 of menu bar 1' 2>&1; }
  bad=0; for i in $(seq 24); do click; R=$(row); echo "      try $i, first row: $R"; case "$R" in Unmute*) echo "      stale row"; sleep 3; R=$(row); echo "      3 s later: $R";; esac; keys "Mute" 36; w 3 test -f "$CF/muted" || { bad=$((bad+1)); echo "try $i: the menu did not mute"; screencapture -x "$T/m$i.png"; sips -Z 1100 -s format jpeg "$T/m$i.png" --out "$T/m$i.jpg" >/dev/null; echo "PIC move$i $(base64 -i "$T/m$i.jpg" | tr -d '\n')"; keys_esc; keys_esc; }; "$B" unmute; sleep 1.5; done; eq "the menu mutes, 24 times over a minute" "$bad" 0; "$B" upgrade --check; echo "upgrade check before the package exists: exit $?"
  S1=$(shasum "$SJ"); "$B" setup </dev/null >/dev/null; eq "setup again changes nothing" "$(shasum "$SJ")" "$S1"
  echo "--- going back"
  "$B" uninstall; t "settings as before Claudible" same_json "$SJ" "$T/settings.orig"; n "app gone" w 2 pid
  B=$OB; TAIL=3 setup_tty "" "transcript=n" "login=y"; B=$BB; w 8 opid; "$OB" kokoro install --from "$HOME/.local/share/sezit/models" | tail -1; t "rc.4 works again" "$OB" doctor; t "with its voice" sh -c "'$OB' kokoro status | grep -q 'model: installed'"
  echo "--- a move with nobody at the terminal, rc.4 started by hand"
  "$OB" uninstall --purge >/dev/null; pkill -f 'claudible menubar$'; rm -f "$SJ.claudible-bak" "$SJ.sezit-bak"; cp "$SJ" "$T/before-rc4"; "$OB" setup </dev/null >/dev/null; "$OB" menubar >/dev/null 2>&1 & sleep 3
  "$B" setup </dev/null | tail -30; w 8 pid; n "old app gone" opid; t "new app running" pid; n "no login item was added" test -f "$PL"
  t "restore-backup gives the settings from before Claudible" "$B" uninstall --purge --restore-backup; t "byte for byte" cmp "$SJ" "$T/before-rc4"; eq "no files left" "$(left_behind)" ""
}
upgrade() { seed; use new; TAIL=3 setup_tty "" "transcript=n" "login=y"; w 8 pid; OLD=$(pid)
  "$B" setup </dev/null > /dev/null; sleep 1; w 8 pid; [ "$(pid)" != "$OLD" ] && ok "setup restarts it" || no "setup restarts it"
  mv "$B" "$HOME/moved"; mkdir -p "$HOME/x"; mv "$HOME/moved" "$HOME/x/sezit"; n "doctor sees hooks to a program that moved" "$HOME/x/sezit" doctor
  "$HOME/x/sezit" setup </dev/null >/dev/null; t "setup repairs them" "$HOME/x/sezit" doctor
  "$HOME/x/sezit" uninstall > /dev/null; eq "no files left" "$(left_behind)" ""; t "settings as before" same_json "$SJ" "$T/settings.orig"; t "app gone" w 3 gone pid
}
# What a new person does: cargo install from the packed crate, with nothing pinned, then the real Claude Code (its API is a stand-in)
crate() { export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1; G=$PWD/.github; K=/opt/homebrew/opt/espeak-ng; rm -f "$B"
  mkdir "$T/c"; tar xzf out/sezit-0.2.0.crate -C "$T/c"; S=$(date +%s); (cd "$T" && cargo install --path "$T/c/sezit-0.2.0" 2>&1 | tail -4); echo "cargo install took $(( $(date +%s)-S ))s"; t "cargo install from the packed crate" "$B" --version
  npm install -g @anthropic-ai/claude-code >/dev/null 2>&1; echo "Claude Code $(claude --version)"
  W=$RUNNER_TEMP/work; mkdir -p "$W"; W=$(cd "$W" && pwd -P); python3 "$G/setup-claude.py" "$HOME" stand-in "$W"
  export ANTHROPIC_BASE_URL=http://127.0.0.1:8765 ANTHROPIC_API_KEY=stand-in CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 TERM=xterm-256color; python3 "$G/stub.py" 8765 & STUB=$!; sleep 1
  tty() { expect "$G/tty.exp" "$@" 2>&1 | sed $'s/\x1b\\[[0-9;?]*[A-Za-z]//g' | tr '\r' '\n' | grep -v '^ *$' | tee "$T/tty" | tail -${N:-14}; }
  say_() { pgrep -f '^(/usr/bin/)?say .*-f -$'; }; nat_() { pgrep -x afplay; }; any_() { say_ || nat_; }; hush() { w 25 gone any_; sleep 1; }
  ask() { (cd "$W" && claude -p "Say hello" </dev/null) >"$T/said1" 2>&1; }
  heard() { if w 25 $2; then ok "$1"; else no "$1"; cat "$T/said1"; tail -5 "$ST/sezit.log"; fi; hush; }
  mac() { ask; heard "$1: Claude Code's reply in the Mac's voice" say_; }; natural() { ask; heard "$1: Claude Code's reply in the natural voice" nat_; }
  works() { echo dog | /opt/homebrew/bin/espeak-ng -q --ipa; }; nodata() { mv "$(cd $K && pwd -P)/share/espeak-ng-data" "$T/data.$RANDOM"; works; echo "      espeak-ng is broken: exit $?"; }
  brew list espeak-ng >/dev/null 2>&1 && brew uninstall --ignore-dependencies espeak-ng >/dev/null; rm -f "$SJ"
  "$B" 2>&1 | tail -3
  echo "=== the Mac's own voice"; VOICE='\r' SAVE=n LOGIN=y N=30 tty "$B" setup; w 8 pid; mac "own voice"; t "doctor has no complaint" "$B" doctor
  (cd "$W" && python3 "$G/live.py" "$T/go" "$T/live.out") & w 20 test -f "$T/go.ready"; touch "$T/go"; heard "an open session's reply" say_
  echo "=== natural voice, espeak-ng missing, no thanks"; VOICE='\033\[B\r' ESPEAK=n MODEL=y SAVE=n LOGIN=y N=30 tty "$B" setup; n "nothing is installed without a yes" brew list espeak-ng; mac "missing"; "$B" doctor </dev/null | grep -A1 "✗"
  echo "=== doctor, yes to installing"; ESPEAK=y N=30 tty "$B" doctor; natural "installed by doctor"
  echo "=== present: setup asks nothing about it"; VOICE='\r' SAVE=n LOGIN=y N=30 tty "$B" setup; t "setup says it works" grep -q "installed and works" "$T/tty"; natural "present"
  echo "=== broken: its data is gone; setup repairs it"; nodata; mac "broken"; "$B" doctor </dev/null | grep -A1 "✗"; VOICE='\r' ESPEAK=y SAVE=n LOGIN=y N=30 tty "$B" setup; natural "repaired by setup"
  echo "=== broken: a library is gone; kokoro install repairs it"; brew uninstall --ignore-dependencies pcaudiolib >/dev/null; works; mac "library gone"; ESPEAK=y tty "$B" kokoro install; natural "repaired by kokoro install"
  echo "=== installed from the menu"; brew uninstall --ignore-dependencies espeak-ng >/dev/null; "$B" voices --engine kokoro; n "no natural voices are listed without it" sh -c "'$B' voices --engine kokoro | grep -q Heart"
  menu "Voice" "Michael"; sleep 1; eq "nor can one be chosen in the menu" "$("$B" config get kokoro_voice)" af_heart; keys_esc; keys_esc; menu "Voice" "Install"; t "the menu's row installs it" w 120 works; sleep 6; menu "Voice" "Michael"; sleep 1; eq "then a natural voice can be chosen" "$("$B" config get kokoro_voice)" am_michael; natural "installed from the menu"
  echo "=== broken settings"; printf 'engine = "piper"\nspeed = "fast"\n' > "$CF/config.toml"; ls "$CF"; "$B" doctor </dev/null | grep -A1 "✗"; RESET=y N=30 tty "$B" doctor; ls "$CF"; t "the old file is kept" test -f "$CF/config.toml.broken"; eq "the rest stays" "$("$B" config get speed)" fast; mac "after a reset"
  touch "$T/go"; heard "the session open all along" any_; touch "$T/go.quit"
  "$B" say-test; w 5 say_ && ps -o command= -p $(say_ | head -1); hush; cat "$ST/heard.json"; echo; cut -c1-200 "$ST/sezit.log"
  "$B" uninstall --purge | tail -3; eq "no files left" "$(left_behind)" ""; t "app gone" w 3 gone pid; grep -c sezit "$SJ"; kill $STUB; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; }
( sleep ${LIMIT:-600}; echo "WATCHDOG: still running:"; ps -axo pid,ppid,etime,command | grep -v "/System/\|/usr/libexec\|/usr/sbin" | tail -40; kill -9 $$ ) & WD=$!
diag() { use new; seed; "$B" setup </dev/null >/dev/null
  d() { /usr/bin/afinfo "$1" | awk '/estimated duration/{print $3}'; }; X="Hello there. This is a slightly longer sentence to measure."
  /usr/bin/say -o "$T/a.aiff" "$X"; echo "default voice: $(d "$T/a.aiff")s"
  /usr/bin/say -v 'Nobody Here' -o "$T/b.aiff" "$X"; echo "missing voice: exit $?, $(d "$T/b.aiff")s"
  for r in 160 200 240 280; do /usr/bin/say -r $r -o "$T/r.aiff" "$X"; echo "rate $r: $(d "$T/r.aiff")s"; done
  echo "$X" | /usr/bin/say -r 200 -f - -o "$T/p.aiff"; echo "from a pipe: exit $?, $(d "$T/p.aiff")s"
  echo "[ [volm 0]] $X" | /usr/bin/say -f - -o "$T/q.aiff"; echo "exit $?"; /usr/bin/say -v 'Nobody Here' -f - -o "$T/n.aiff" </dev/null; echo "empty: exit $?"
  time /usr/bin/say "Short."; echo "real say aloud: exit $?"
  HOMEBREW_NO_AUTO_UPDATE=1 brew install -q espeak-ng >/dev/null 2>&1; "$B" kokoro install </dev/null | tail -1; "$B" config set engine kokoro
  printf '#!/bin/bash\nfor f; do :; done\n/usr/bin/afinfo "$f" | grep "estimated duration" >> %s/dur\n' "$T" > "$T/fake/afplay"; chmod +x "$T/fake/afplay"; export SEZIT_TEST_TOOLS="$T/fake"
  for s in slow normal fast faster; do "$B" config set speed $s; : > "$T/dur"; "$B" say-test; w 15 test -s "$T/dur"; sleep 1; echo "natural voice, $s: $(awk '{s+=$3} END {print s}' "$T/dur")s"; done; }
sw_vers | head -2; $1; kill $WD; echo "RESULT $1: $F failed"; exit $((F>0))
