#!/bin/bash
# Opens the settings window by hand on a disposable Mac and takes its picture.
# Pictures are printed as base64, since that is all that can be read from here.
B=$PWD/target/debug/sezit; T=$RUNNER_TEMP/w; mkdir -p "$T"
ok() { echo "PASS  $1"; }; no() { echo "FAIL  $1"; }
eq() { if [ "$2" = "$3" ]; then ok "$1"; else no "$1 (got: $2 | want: $3)"; fi; }
w() { local s=$1; shift; for _ in $(seq $((s*5))); do "$@" >/dev/null 2>&1 && return 0; sleep .2; done; return 1; }
t() { local n=$1; shift; if "$@" >/dev/null 2>&1; then ok "$n"; else no "$n"; fi; }
gone() { ! "$@" >/dev/null 2>&1; }
se() { osascript -e "tell application \"System Events\" to tell process \"sezit\" to $1" 2>&1; }
clickat() { osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const p={x:$1,y:$2}; for (const t of [5,1,2]) { \$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, t, p, 0)); delay(0.05); }"; }
mid() { se "get {position, size} of $1" | awk -F', ' '{print $1+$3/2, $2+$4/2}'; }
tray() { clickat $(mid "menu bar item 1 of menu bar (count of menu bars)") & sleep 1.5; }
menu() { tray; osascript -e "tell application \"System Events\" to keystroke \"$1\"" -e 'delay 0.3' -e 'tell application "System Events" to key code 36'; sleep 2; }
key() { osascript -e "tell application \"System Events\" to $1"; sleep ${2:-1}; }
pic() { local r; r=$(se 'get {position, size} of window 1' | awk -F', ' '{print $1-30","$2-30","$3+60","$4+60}'); screencapture -x -R"$r" "$T/$1.png"; sips -s format jpeg -s formatOptions 85 "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
C() { "$B" config get "$1"; }
cat > "$T/f.js" <<'J'
// By position: elements asked for by name all turn into the first of that name.
function run([name, act]) { const p = Application('System Events').processes.byName('sezit'); let out = 'not found';
  const ok = (n) => n && (n === name || (name.endsWith('*') && n.startsWith(name.slice(0, -1))));
  const walk = (e) => { const u = e.uiElements, r = u.role(), t = u.title(), d = u.description(), v = u.value();
    for (let i = 0; i < r.length; i++) {
      if (act === 'text' ? r[i] === 'AXStaticText' && String(v[i]).includes(name) : ['AXButton','AXRadioButton','AXCheckBox','AXSwitch'].includes(r[i]) && (ok(d[i]) || ok(t[i]))) {
        out = [r[i], v[i], t[i], d[i]].join(' '); if (act === 'press') u[i].actions.byName('AXPress').perform(); return true; }
      if (/AXGroup|AXScrollArea|AXToolbar|AXRadioGroup|AXSheet/.test(r[i]) && walk(u[i])) return true; } return false; };
  for (let i = 0; i < p.windows.length; i++) if (walk(p.windows[i])) break; return out; }
J
press() { osascript -l JavaScript "$T/f.js" "$1" press "$2" 2>&1; sleep ${3:-1.2}; }
sees() { osascript -l JavaScript "$T/f.js" "$1" text | grep -q AXStaticText; }
has() { osascript -l JavaScript "$T/f.js" "$1" look | grep -q AX; }
pane() { press "$1" 0 1; eq "pane $1" "$(se 'get title of window 1')" "$1"; }
seed='{"model":"opus","hooks":{"Stop":[{"hooks":[{"type":"command","command":"/usr/bin/true"}]}]}}'
mkdir -p ~/.claude; echo "$seed" > ~/.claude/settings.json
if [ "$1" = real ]; then
  # The real Claude Code, with a stand-in for its API
  full() { screencapture -x "$T/$1.png"; sips -Z 1100 -s format jpeg "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
  sw_vers; npm install -g @anthropic-ai/claude-code >/dev/null 2>&1; claude --version
  rm -f ~/.claude/settings.json; W=$RUNNER_TEMP/work; mkdir -p "$W"; W=$(cd "$W" && pwd -P); python3 .github/setup-claude.py "$HOME" stand-in "$W"
  export ANTHROPIC_BASE_URL=http://127.0.0.1:8765 ANTHROPIC_API_KEY=stand-in CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 TERM=xterm-256color
  python3 .github/stub.py 8765 & sleep 1; G=$PWD/.github
  say_() { pgrep -f '^(/usr/bin/)?say .*-f -$'; }
  hush() { w 15 gone say_; }
  by() { local n=$1; shift; if w 10 say_; then ok "$n"; echo "      by $(ps -o command= -p "$(ps -o ppid= -p "$(say_ | head -1)")")"; else no "$n"; full "silent-$((++SN))"; tail -5 ~/.local/state/*/*.log; fi; hush; }
  ask() { (cd "$W" && claude -p "Say hello" </dev/null) >"$T/said" 2>&1; }
  live() { (cd "$W" && python3 "$G/live.py" "$T/go" "$T/live.out") & w 20 test -f "$T/go.ready"; }
  A=/Applications/Sezit.app; X=$A/Contents/MacOS/sezit
  if [ "$2" = folder ]; then
  packaging/app.sh --install 2>&1 | tail -2; sleep 4; press Connect 0 2; ask; by "a reply"
  press "Uninstall…" 0 1.5; press Uninstall 0 4; echo "export CLAUDE_CONFIG_DIR=$HOME/claude-of-my-own" | tee -a ~/.zshrc >> ~/.bash_profile; echo "shell $SHELL, account $(dscl . -read ~ UserShell)"; for z in /bin/zsh /bin/bash; do time $z -l -i -c "printf '%s' \"[\$CLAUDE_CONFIG_DIR]\"" </dev/null; echo; done; mkdir -p ~/claude-of-my-own; cp ~/.claude.json ~/claude-of-my-own/
  sudo launchctl asuser $(id -u) sudo -u "$USER" env -i HOME="$HOME" open "$A"; w 10 sees "Welcome to"; full own-folder; press Connect 0 2; t "connects the folder my shell names" grep -q "$X speak" ~/claude-of-my-own/settings.json
  export CLAUDE_CONFIG_DIR=$HOME/claude-of-my-own; ask; by "a folder of my own: a reply"; "$X" doctor
  sleep 15; cat ~/.local/state/sezit/sezit.log; exit 0; fi
  time cargo install claudible --version 0.1.0-rc.4 --locked >/dev/null 2>&1; ~/.cargo/bin/claudible setup </dev/null 2>&1 | tail -4; (~/.cargo/bin/claudible menubar >/dev/null 2>&1 &); sleep 2
  ask; cat "$T/said"; by "the old Claudible reads a reply"
  live; touch "$T/go"; by "and in an open session"
  if [ "$2" = cargo ]; then cp target/release/sezit ~/.cargo/bin/sezit; ~/.cargo/bin/sezit setup </dev/null 2>&1 | tail -12; ask; by "0.1.0's way: reads a reply after setup"; touch "$T/go"; by "0.1.0's way: also in the open session"; fi
  packaging/app.sh --install 2>&1 | tail -2; sleep 5; ask; by "app open, nothing pressed: a reply"
  has "Use This Copy" && press "Use This Copy" 0 2; has "Move Over" && press "Move Over" 0 3; has "Connect" && press Connect 0 2; grep '"command"' ~/.claude/settings.json; t "says connected" sees "Connected"
  ask; by "app connected: a reply in a new session"; touch "$T/go"; by "app connected: a reply in the open session"
  "$X" config set archive_enabled true; "$X" config get archive_dir; ask; by "with transcripts saved"; ls -R ~/Documents | tail -4; "$X" config set archive_enabled false
  "$X" config set engine kokoro; ask; by "natural voice chosen but not there"; t "says the Mac voice stands in" sees "own voice"; full stand-in; "$X" config set engine say
  for m in everything summary; do "$X" config set read_mode $m; ask; by "reading: $m"; done; "$X" config set read_mode final-answer
  "$X" doctor; "$X" mute; ask; w 4 say_ && no "muted is silent" || ok "muted is silent"; full muted; press Unmute 0 2; t "Unmute works" gone test -e ~/.config/sezit/muted; t "says it came while muted" sees "came while muted"
  ask; by "and reads again"; t "says it was read" sees "Last reply read aloud"; full read
  python3 -c 'import json,os,sys; p=os.path.expanduser("~/.claude/settings.json"); d=json.load(open(p)); d["disableAllHooks"]=True; json.dump(d,open(p,"w"))'; ask; w 4 say_ && no "hooks off is silent" || ok "hooks off is silent"; t "says hooks are off" sees "disableAllHooks"; full off; "$X" doctor | grep "✗" -A1
  python3 -c 'import json,os,sys; p=os.path.expanduser("~/.claude/settings.json"); d=json.load(open(p)); del d["disableAllHooks"]; json.dump(d,open(p,"w"))'
  M="/Library/Application Support/ClaudeCode"; sudo mkdir -p "$M"; echo '{"allowManagedHooksOnly":true}' | sudo tee "$M/managed-settings.json"; ask; w 4 say_ && no "an organization's rule is silent" || ok "an organization's rule is silent"; sleep 1; t "says who" sees "Your organization"; full organization; "$X" doctor | grep "✗" -A1; sudo rm "$M/managed-settings.json"
  ask; by "and reads again after that"
  touch "$T/go.quit"
  cat ~/.local/state/sezit/sezit.log; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
fi
if [ "$1" = espeak ] || [ "$1" = routes ]; then
  full() { screencapture -x "$T/$1.png"; sips -Z 1100 -s format jpeg "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
  A=/Applications/Sezit.app; X=$A/Contents/MacOS/sezit; S=~/.cargo/bin/sezit; mkdir -p ~/.cargo/bin; export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1
  # Through a file: a menu bar app started by setup would keep a pipe open.
  tty() { local o="$T/tty.$RANDOM"; expect .github/tty.exp "$@" >"$o" 2>&1 </dev/null; sed $'s/\x1b\\[[0-9;?]*[A-Za-z]//g' "$o" | tr '\r' '\n' | grep -v '^ *$' | tail -${N:-14}; }
  say_() { pgrep -f '^(/usr/bin/)?say .*-f -$'; }; nat_() { pgrep -x afplay; }; any_() { say_ || nat_; }
  hush() { w 25 gone any_; sleep 1; }
  from() { local p; p=$(ps -o command= -p "$(ps -o ppid= -p "$( (say_; nat_) | head -1)")"); case "$p" in *"$2"*) ok "$1";; *) no "$1 (by $p)";; esac; }
fi
if [ "$1" = espeak ]; then
  python3 -c 'import json; print(json.dumps({"type":"user","message":{"role":"user","content":"Hi"}})); print(json.dumps({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Hello there, this reply has a few more words to say."}]}}))' > "$T/t.jsonl"
  reply() { local b=${1:-$S}; echo "{\"session_id\":\"a\",\"transcript_path\":\"$T/t.jsonl\",\"cwd\":\"/tmp\",\"hook_event_name\":\"Stop\"}" | env -i HOME="$HOME" PATH=/usr/bin:/bin "$b" speak; }
  natural() { reply $2; if w 25 nat_; then ok "$1: natural voice"; else no "$1: natural voice"; tail -4 ~/.local/state/sezit/sezit.log; fi; hush; }
  mac() { reply $2; if w 15 say_; then ok "$1: Mac's voice"; else no "$1: Mac's voice"; tail -4 ~/.local/state/sezit/sezit.log; fi; hush; }
  K=/opt/homebrew/opt/espeak-ng; nodata() { mv "$(cd $K && pwd -P)/share/espeak-ng-data" "$T/data.$RANDOM"; echo dog | /opt/homebrew/bin/espeak-ng -q --ipa; echo "      broken: exit $?"; }
  brew list espeak-ng >/dev/null 2>&1 && brew uninstall --ignore-dependencies espeak-ng
  cp target/release/sezit "$S"
  if [ "$2" != app ]; then
  echo "== setup, new, espeak-ng missing, answer no"; VOICE='\033\[B\r' ESPEAK=n MODEL=y SAVE=n LOGIN=n N=30 tty "$S" setup; t "nothing installed without a yes" gone brew list espeak-ng
  mac "missing"
  echo "== doctor, answer yes"; ESPEAK=y tty "$S" doctor; natural "after doctor, no file edited"
  echo "== broken: no data; setup with Kokoro already chosen"; nodata; mac "broken"; VOICE='\r' ESPEAK=y SAVE=n LOGIN=n N=30 tty "$S" setup; natural "after setup repaired it"
  echo "== broken: a library is gone; doctor"; brew uninstall --ignore-dependencies pcaudiolib; echo dog | /opt/homebrew/bin/espeak-ng -q --ipa; mac "library gone"; ESPEAK=y tty "$S" doctor; natural "after doctor repaired it"
  echo "== not linked"; brew unlink espeak-ng; natural "installed but not linked"; brew link espeak-ng
  echo "== a leftover ESPEAK_DATA_PATH"; echo "{\"session_id\":\"a\",\"transcript_path\":\"$T/t.jsonl\",\"cwd\":\"/tmp\",\"hook_event_name\":\"Stop\"}" | ESPEAK_DATA_PATH=/nowhere "$S" speak; t "leftover data path: natural voice" w 25 nat_; hush
  echo "== settings with a voice and an engine that aren't there"; printf 'engine = "kokoro"\nkokoro_voice = "af_nobody"\nspeed = "fast"\n' > ~/.config/sezit/config.toml; natural "missing voice"; RESET=y tty "$S" doctor; eq "voice put right" "$("$S" config get kokoro_voice)" af_heart; cat ~/.config/sezit/config.toml | head -20
  printf 'engine = "piper"\nspeed = "fast"\n' > ~/.config/sezit/config.toml; mac "missing engine"; RESET=y tty "$S" doctor; eq "the rest stays" "$("$S" config get speed)" fast
  else "$S" kokoro install </dev/null 2>&1 | tail -1; fi
  echo "== settings: a system voice chosen, espeak-ng missing"; "$S" config set engine say; brew uninstall --ignore-dependencies espeak-ng 2>/dev/null; ESPEAK='n\r' tty packaging/app.sh --install; sleep 4; has Connect && press Connect 0 3; has "Use This Copy" && press "Use This Copy" 0 3
  t "connected" sees "Connected"; for b in Connect Reconnect "Use This Copy"; do has "$b" && no "no button to connect: $b" || ok "no button to connect: $b"; done; full g-connected
  pane Voice; t "says it isn't installed" sees "Not installed."; has "Heart*" && no "no natural voices offered" || ok "no natural voices offered"; t "system voices are" has "Samantha*"; has Download && no "no download yet" || ok "no download yet"; pic v-missing
  tray; key 'keystroke "v"' .5; key 'key code 124' 1; full m-missing; key 'key code 53' .3; key 'key code 53' .3
  press Install 0 1; t "says it is installing" sees "Installing it with Homebrew"; pic v-installing; t "installed" w 60 sees "Installed with Homebrew and working. Version"; t "and says when" sees "Sezit installed it:"; t "natural voices appear" w 10 has "Heart*"; pic v-ready
  press "Heart*" 0 2; eq "natural voice chosen" "$("$X" config get engine)" kokoro; natural "after choosing it" "$X"
  tray; key 'keystroke "v"' .5; key 'key code 124' 1; full m-ready; key 'key code 53' .3; key 'key code 53' .3
  echo "== removed while a natural voice is chosen"; brew uninstall --ignore-dependencies espeak-ng >/dev/null 2>&1; t "says so" w 10 sees "Heart is still your choice"; has "Heart*" && no "natural voices are gone" || ok "natural voices are gone"; pic v-removed; mac "removed" "$X"; eq "the choice is kept" "$("$X" config get engine)" kokoro
  pane General; t "General says so" sees "natural voice isn't ready"; t "and which voice read" sees "own voice"; full g-removed
  brew install -q espeak-ng >/dev/null 2>&1; pane Voice; t "back after an install in a terminal" w 15 has "Heart*"; natural "and used again, nothing pressed" "$X"
  echo "== broken"; nodata; key 'keystroke "w" using command down'; open -a "$A"; sleep 2; pane Voice; t "says it doesn't work" w 70 sees "but it doesn't work"; has "Heart*" && no "broken: no natural voices" || ok "broken: no natural voices"; pic v-broken; press Repair 0 1; pic v-repairing; t "repaired" w 60 sees "Sezit repaired it:"; pic v-repaired; natural "after Repair" "$X"
  echo "== an install that fails"; brew uninstall --ignore-dependencies espeak-ng >/dev/null 2>&1; sudo mv /opt/homebrew/bin/brew "$T/brew"; printf '#!/bin/sh\nexit 1\n' > "$T/nobrew"; chmod +x "$T/nobrew"; sudo cp "$T/nobrew" /opt/homebrew/bin/brew; sleep 2; press Install 0 4; t "says why it failed" sees "failed: brew exited with"; t "Try Again" has "Try Again"; pic v-failed
  echo "== no Homebrew"; sudo rm /opt/homebrew/bin/brew; sleep 3; t "Get Homebrew" has "Get Homebrew"; pic v-no-brew; sudo mv "$T/brew" /opt/homebrew/bin/brew; sleep 2; press "Try Again" 0 1; t "Try Again works" w 60 sees "Sezit installed it:"
  echo "== the last reply over an update"; natural "before the update" "$X"; pane General; t "read" sees "Last reply read aloud"; ESPEAK='n\r' tty packaging/app.sh --install | tail -1; sleep 5; open -a "$A"; sleep 2; pane General; t "still there after an update" sees "Last reply read aloud"; full g-updated
  rm ~/.local/state/sezit/heard.json; sleep 2; t "a reply an older version read" sees "Last reply arrived"; full g-older
  press "Check Now" 0 4; t "all good" has "All Good"
  cat ~/.local/state/sezit/sezit.log | cut -c1-240; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
fi
if [ "$1" = routes ]; then
  npm install -g @anthropic-ai/claude-code >/dev/null 2>&1; claude --version; rm -f ~/.claude/settings.json; W=$RUNNER_TEMP/work; mkdir -p "$W"; W=$(cd "$W" && pwd -P); python3 .github/setup-claude.py "$HOME" stand-in "$W"
  export ANTHROPIC_BASE_URL=http://127.0.0.1:8765 ANTHROPIC_API_KEY=stand-in CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 TERM=xterm-256color; python3 .github/stub.py 8765 & sleep 1
  by() { (cd "$W" && claude -p "Say hello" </dev/null) >/dev/null 2>&1; if w 15 any_; then from "$1" "$2"; else no "$1: silent"; tail -4 ~/.local/state/sezit/sezit.log; grep '"command"' ~/.claude/settings.json; fi; hush; }
  P=~/Library/LaunchAgents/com.sezit.menubar.plist; bars() { pgrep -fl 'sezit menubar|MacOS/sezit$'; }; one() { bars; eq "$1" "$(bars | wc -l | tr -d ' ')" 1; }
  C=.cargo/bin/sezit; get() { time CARGO_TARGET_DIR=$PWD/target cargo install --locked --path . 2>&1 | tail -3; }
  echo "== cargo alone"; get; VOICE='\r' SAVE=n LOGIN=y N=20 tty "$S" setup; by "cargo alone" $C; sleep 1; one "one menu bar app"; t "login item: cargo" grep -q "$C" $P
  echo "== then the app"; packaging/app.sh --install 2>&1 | tail -2; sleep 5; one "the app took the menu bar"; t "says another copy" sees "another copy"; by "until a press, cargo's still reads" $C; press "Use This Copy" 0 3; by "app after cargo" MacOS; t "login item: app" grep -q "$X" $P
  cargo uninstall sezit 2>&1 | tail -1; by "app, cargo's copy removed" MacOS; "$X" doctor | grep -v "^✓"
  echo "== updating the app while it's open"; p0=$(pgrep -f MacOS/sezit$); packaging/app.sh --install 2>&1 | tail -1; sleep 5; one "one app after an update"; [ "$p0" != "$(pgrep -f MacOS/sezit$)" ] && ok "and it's the new one" || no "and it's the new one"; by "app after an update" MacOS
  echo "== then cargo"; get; by "until setup, the app still reads" MacOS; VOICE='\r' SAVE=n LOGIN=y N=20 tty "$S" setup; by "cargo after the app" $C; t "login item: cargo again" grep -q "$C" $P; sleep 1; one "cargo's took the menu bar"
  echo "== the one in use is removed"; pkill -f "sezit menubar"; cargo uninstall sezit 2>&1 | tail -1; open "$A"; sleep 5; t "the app sees it's gone" sees "a copy that's gone"; press "Use This Copy" 0 3; by "app takes over from a missing cargo copy" MacOS
  pkill -f MacOS/sezit; mv "$A" ~/.Trash/away.app; get; HOOKS=y N=30 tty "$S" doctor; by "cargo takes over from a missing app" $C; t "login item follows" grep -q "$C" $P
  echo "== the app alone"; "$S" uninstall </dev/null | tail -2; cargo uninstall sezit 2>&1 | tail -1; packaging/app.sh --install 2>&1 | tail -1; sleep 5; press Connect 0 3; by "app alone" MacOS; press "Open at Login" 0 2; t "login item: app alone" grep -q "$X" $P; press "Check Now" 0 3; t "all good" has "All Good"
  cat ~/.local/state/sezit/sezit.log | cut -c1-240; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
fi
if [ "$1" = ship ]; then
  full() { screencapture -x "$T/$1.png"; sips -Z 1100 -s format jpeg "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
  brew list espeak-ng >/dev/null 2>&1 && echo "note: espeak-ng is already here from Homebrew"; which cmake
  packaging/espeak-ng.sh target/espeak-ng > "$T/esp" 2>&1; tail -3 "$T/esp"; ls -la target/espeak-ng/ship; du -sh target/espeak-ng/ship
  ESPEAK_NG=target/espeak-ng/ship packaging/app.sh --dmg 2>&1 | tail -8; D=$(ls -t target/app.*/*.dmg | head -1); ls -la "$D"; du -sh target/app.*/*.app; find target/app.*/*.app -maxdepth 4 | grep -v espeak-ng-data/ | sed 's/.*\.app/app/'
  wc -c target/app.*/*.app/Contents/Resources/licenses/LIBRARIES; grep -c '^=====' target/app.*/*.app/Contents/Resources/licenses/LIBRARIES
  for i in $(seq 1 1); do codesign --verify --strict --deep --verbose=2 target/app.*/*.app; done
  hdiutil attach -quiet "$D"; V=$(ls -d /Volumes/*/*.app); echo "$V"; open "$V"; sleep 5; full from-dmg; t "asks to be moved" sees "Claude Code has to find it there"; se "get {role, subrole, name} of every window"; se "get entire contents of window 1" | cut -c1-300; key "key code 36" 2; gone pgrep -f "Volumes/.*MacOS/sezit" || { echo "note: Return did not quit it"; press Quit 0 2; }; t "and quits" gone pgrep -f 'MacOS/sezit'
  pkill -f "Volumes/.*MacOS/sezit"; sleep 1; N=$(basename "$V"); A=/Applications/$N; X=$A/Contents/MacOS/sezit; ditto "$V" "$A"; hdiutil detach -quiet "$(dirname "$V")"
  open "$A"; sleep 4; t "welcome" sees "Welcome to"; pic welcome; key 'key code 36' 2; t "Return connects" sees "Connected"; eq "hooks run the app" "$(grep -c "$X" ~/.claude/settings.json)" 2; pic after-welcome
  "$X" kokoro install </dev/null 2>&1 | tail -1; "$X" config set engine kokoro; sleep 2; pane Voice; sees "small helper" && no "helper is inside" || ok "helper is inside"; pic ship-voice
  press "Play a sample of Emma*" 0 1; t "natural sample plays without Homebrew" w 20 pgrep -x afplay; cat ~/.local/state/sezit/sezit.log
  HOMEBREW_NO_AUTO_UPDATE=1 brew install -q espeak-ng >/dev/null 2>&1; same=0
  while read -r l; do a=$(echo "$l" | ESPEAK_DATA_PATH="$A/Contents/Resources/espeak-ng-data" "$A/Contents/Helpers/espeak-ng" -q -b 1 -v en-us --ipa); b=$(echo "$l" | /opt/homebrew/bin/espeak-ng -q -b 1 -v en-us --ipa); [ "$a" = "$b" ] && same=$((same+1)) || echo "differs: $a | $b"; done < <(grep -hE '^[A-Z][a-z ,]{30,}' README.md docs/*.md CHANGELOG.md CONTRIBUTING.md | head -25; echo "the"; echo "in it"; echo "déjà vu at the café")
  echo "$same lines give the same sounds as Homebrew's espeak-ng"
  SEZIT_TEST_MODEL_DIR=$HOME/.local/share/sezit/models cargo test --locked token_ids -- --ignored 2>&1 | grep "^test .*token\|panicked\|error" | head
  ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
fi
if [ "$1" = app ]; then
  full() { screencapture -x "$T/$1.png"; sips -Z 1100 -s format jpeg "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
  A=/Applications/Sezit.app; X=$A/Contents/MacOS/sezit; running() { pgrep -fl 'MacOS/sezit'; }
  mkdir -p ~/.cargo/bin; cp target/release/sezit ~/.cargo/bin/sezit; ~/.cargo/bin/sezit setup </dev/null | tail -3; ~/.cargo/bin/sezit menubar >/dev/null 2>&1 & sleep 3
  t "a cargo copy runs" pgrep -f 'cargo/bin/sezit menubar$'
  time packaging/app.sh --install; sleep 4
  t "app runs from Applications" running; t "the cargo copy made way" gone pgrep -f 'cargo/bin/sezit menubar$'
  codesign -dv "$A" 2>&1 | grep -i "signature\|identifier\|teamid"; du -sh "$A"; spctl --status; spctl -a -vv "$A"
  eq "Settings opens by itself" "$(se 'count of windows')" 1; t "says it is another copy" sees "Connected to another copy"; pic app-elsewhere
  press "Use This Copy" 0 2; t "connected" sees "Connected"; n0=$(grep -c "$X" ~/.claude/settings.json); eq "both hooks run the app" "$n0" 2
  key 'keystroke "w" using command down'; eq "window closed" "$(se 'count of windows')" 0
  open -a "$A"; sleep 2; eq "opening again shows Settings" "$(se 'count of windows')" 1; eq "still one app" "$(running | wc -l | tr -d ' ')" 1
  python3 -c 'import json; print(json.dumps({"type":"user","message":{"role":"user","content":"Hi"}})); print(json.dumps({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Hello from the app, which has a few more words to say here."}]}}))' > "$T/t.jsonl"
  echo "{\"session_id\":\"a\",\"transcript_path\":\"$T/t.jsonl\",\"cwd\":\"/tmp\",\"hook_event_name\":\"Stop\"}" | "$X" speak; t "a reply is spoken" w 5 pgrep -x say; "$X" stop
  pane Updates; pic app-updates; t "says Mac app" sees "Mac app"; pane Voice; pic app-voice
  pane General; press "Open at Login" 0 2; t "login item runs the app" grep -q "$X" ~/Library/LaunchAgents/com.sezit.menubar.plist
  menu "Quit"; t "quits" w 4 gone running; launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.sezit.menubar.plist; sleep 3; t "starts at login" running; eq "quietly" "$(se 'count of windows')" 0
  open -a "$A"; sleep 2; eq "opened after a login start: Settings" "$(se 'count of windows')" 1; eq "one app then too" "$(running | wc -l | tr -d ' ')" 1; running
  open /Applications; sleep 2; full finder
  press "Uninstall…" 0 1.5; full app-alert; press Uninstall 0 4; t "uninstall quits it" gone running; grep -c sezit ~/.claude/settings.json
  # Coming from Claudible, this app's old name
  mkdir -p ~/.config/claudible ~/.claude; echo 'speed = "fast"' > ~/.config/claudible/config.toml
  python3 -c 'import json,os; h=lambda c: [{"hooks":[{"type":"command","command":"/Users/runner/.cargo/bin/claudible "+c}]}]; json.dump({"hooks":{"Stop":h("speak"),"UserPromptSubmit":h("stop")}}, open(os.path.expanduser("~/.claude/settings.json"),"w"))'
  open "$A"; sleep 4; t "sees the old app" sees "Claudible is still here"; full move-over; press "Move Over" 0 3; t "moved over" sees "Connected"; eq "old settings kept" "$("$X" config get speed)" fast
  eq "hooks moved" "$(grep -c "$X" ~/.claude/settings.json) $(grep -c claudible ~/.claude/settings.json)" "2 0"; full moved-over; ls -d ~/.config/claudible; cat ~/.local/state/sezit/sezit.log; pkill -f 'MacOS/sezit'; sleep 1
  # As a download that was never moved: quarantined, in Downloads
  mkdir -p ~/Downloads/dl; ditto -c -k --keepParent "$A" ~/Downloads/dl/a.zip; mv "$A" ~/.Trash/; (cd ~/Downloads/dl && ditto -x -k a.zip .); xattr -w com.apple.quarantine "0081;$(printf %x $(date +%s));Safari;$(uuidgen)" ~/Downloads/dl/Sezit.app
  xattr -p com.apple.quarantine ~/Downloads/dl/Sezit.app; open ~/Downloads/dl/Sezit.app & sleep 6; full downloaded; running
  spctl -a -vv ~/Downloads/dl/Sezit.app; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
fi
"$B" menubar >"$T/log" 2>&1 & sleep 3
tray; screencapture -x "$T/m.png"; sips -Z 1400 -s format jpeg "$T/m.png" --out "$T/m.jpg" >/dev/null 2>&1; echo "PIC menu $(base64 -i "$T/m.jpg" | tr -d '\n')"
key 'key code 53'
menu "Settings"; w 5 test "$(se 'count of windows')" = 1
eq "one window" "$(se 'count of windows')" 1; eq "opens on General" "$(se 'get title of window 1')" General
if [ "$1" = panes ]; then menu "About"; pic about; key 'keystroke "w" using command down'; fi
if [ "$1" = voice ]; then
  osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to true'; sleep 1
  pane Voice; pic voice-dark
  press Download 0 4; pic downloading; t "progress shown" sees "Downloading"
  S=$(date +%s); w 200 "$B" kokoro status; echo "download took $(( $(date +%s)-S ))s"; sleep 3; pic helper; t "asks for espeak-ng" sees "espeak-ng"
  press Install 0 1; for _ in $(seq 60); do sees espeak-ng || break; sleep 2; done; sleep 2; pic natural
  n1=$(C kokoro_voice); press Michael; eq "natural voice chosen" "$(C kokoro_voice)" am_michael; echo "was $n1, engine $(C engine)"
  press "Play a sample of Emma*" 0 1; pic natural-playing; t "natural sample plays" w 15 pgrep -x afplay
  osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to false'; sleep 2; pic natural-light
  for i in 1 2 3 4 5; do w 12 has "Stop the sample*" || break; sleep 2; has "Stop the sample*" || break; done; has "Stop the sample*" && no "Play comes back when the sample ends" || ok "Play comes back when the sample ends"
else
  t "not connected yet" sees "Not connected"; pic general-off
  press Connect; t "hooks added" test "$(grep -o 'sezit speak\|sezit stop' ~/.claude/settings.json | sort -u | wc -l | tr -d ' ')" = 2; t "says connected" sees Connected
  press "Open at Login"; t "login item on" test -f ~/Library/LaunchAgents/com.sezit.menubar.plist; press "Open at Login"; t "login item off" gone test -f ~/Library/LaunchAgents/com.sezit.menubar.plist
  press "Check Now" 0 3; t "all good" has "All Good"; pic general
  pane Voice; pic voice
  press "Play a sample of Samantha" 0 .5; t "sample plays" w 5 pgrep -x say; pic playing; eq "not chosen by playing" "$(C voice)" none
  press "Stop the sample of Samantha"; t "sample stops" w 3 gone pgrep -x say; t "Play is back" has "Play a sample of Samantha"
  press Samantha; eq "voice chosen" "$(C voice)" Samantha; press Fast; eq "speed chosen" "$(C speed)" fast
  "$B" config set speed slow >/dev/null; "$B" config set voice Fred >/dev/null; sleep 2; has "Slow" && osascript -l JavaScript "$T/f.js" Slow look; osascript -l JavaScript "$T/f.js" Fred look
  pane Reading; pic reading
  press "Short Summary"; eq "read mode" "$(C read_mode)" summary
  se 'get value of incrementors of group 1 of window 1'; osascript -l JavaScript -e "const w=Application('System Events').processes.byName('sezit').windows[0]; const f=(e)=>{for(const c of e.uiElements()){ if(c.role()==='AXIncrementor'){ c.buttons[0].actions.byName('AXPress').perform(); return true } if(f(c)) return true } return false}; f(w)"; sleep 1; eq "longer summary" "$(C summary_sentences)" 4; t "4 sentences" sees "4 sentences"
  press "Say when code is skipped"; eq "code notice off" "$(C code_notice)" false
  press "Save each conversation as a file"; eq "transcripts on" "$(C archive_enabled)" true
  mkdir -p ~/Desktop/notes; press "Choose…" 0 2; key 'keystroke "g" using {command down, shift down}'; key "keystroke \"$HOME/Desktop/notes\""; key 'key code 36' 1; screencapture -x "$T/c.png"; key 'key code 36' 2; eq "folder" "$(C archive_dir)" "$HOME/Desktop/notes"; pic reading-set
  pane Shortcuts; pic shortcuts
  press "Mute or unmute*" 0 .5; pic recording; key 'key code 46 using {control down, option down}'; t "old shortcut does not act while recording" gone test -f ~/.config/sezit/muted; eq "same keys again" "$(C shortcut_mute)" ctrl+alt+m
  press "Mute or unmute*" 0 .5; key 'key code 1 using {control down, option down}'; t "taken keys are refused" sees "already used"; pic taken; key 'keystroke "x"'; t "a bare letter is refused" sees "Not usable"; key 'key code 40 using {command down, shift down}'; eq "new keys" "$(C shortcut_mute)" shift+cmd+k
  key 'key code 40 using {command down, shift down}'; t "new shortcut works" test -f ~/.config/sezit/muted; key 'key code 40 using {command down, shift down}'; t "and again" gone test -f ~/.config/sezit/muted
  press "Repeat last reply*" 0 .5; key 'key code 53'; eq "Esc keeps" "$(C shortcut_repeat)" ctrl+alt+r; press "Repeat last reply*" 0 .5; key 'key code 51'; eq "Delete clears" "$(C shortcut_repeat)" off; pic shortcuts-set
  press "Stop reading*" 0 .5; pane General; key 'key code 40 using {command down, shift down}'; t "leaving the pane ends recording" test -f ~/.config/sezit/muted; "$B" unmute; pane Shortcuts
  press "Stop reading*" 0 .5; key 'keystroke "w" using command down'; eq "command W is a shortcut while recording" "$(C shortcut_stop)" cmd+w
  press "Restore Defaults"; eq "defaults" "$(C shortcut_stop) $(C shortcut_repeat) $(C shortcut_mute)" "ctrl+alt+s ctrl+alt+r ctrl+alt+m"
  pane Updates; press "Check Now" 0 4; pic updates; t "update answer" sees "newest version"; press "Check for updates automatically"; eq "auto check off" "$(C check_updates)" false
  key 'keystroke "w" using command down'; eq "cmd-W closes" "$(se 'count of windows')" 0; t "app still runs" pgrep -f 'sezit menubar$'
  osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to true'; sleep 1
  menu "Settings"; eq "reopens on the same pane" "$(se 'get title of window 1')" Updates; pic updates-dark; pane Shortcuts; pic shortcuts-dark; pane Reading; pic reading-dark; pane Voice; pic voice-dark; pane General; pic general-dark
  press "Uninstall…" 0 1.5; screencapture -x "$T/a.png"; sips -Z 1100 -s format jpeg "$T/a.png" --out "$T/a.jpg" >/dev/null; echo "PIC alert $(base64 -i "$T/a.jpg" | tr -d '\n')"
  key 'key code 53'; t "Cancel keeps it" pgrep -f 'sezit menubar$'; grep -c sezit ~/.claude/settings.json
  press "Uninstall…" 0 1.5; press Uninstall 0 4; t "app quits" gone pgrep -f 'sezit menubar$'; python3 -c 'import json,os,sys; sys.exit(json.load(open(os.path.expanduser("~/.claude/settings.json")))!=json.loads(sys.argv[1]))' "$seed" && ok "Claude's settings as before" || no "Claude's settings as before"; find ~/.config/sezit ~/.local/state/sezit -type f 2>/dev/null
fi
cat "$T/log"; tail -20 ~/.local/state/sezit/sezit.log 2>/dev/null; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
