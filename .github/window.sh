#!/bin/bash
# Opens the settings window by hand on a disposable Mac and takes its picture.
# Pictures are printed as base64, since that is all that can be read from here.
B=$PWD/target/debug/claudible; T=$RUNNER_TEMP/w; mkdir -p "$T"
ok() { echo "PASS  $1"; }; no() { echo "FAIL  $1"; }
eq() { if [ "$2" = "$3" ]; then ok "$1"; else no "$1 (got: $2 | want: $3)"; fi; }
w() { local s=$1; shift; for _ in $(seq $((s*5))); do "$@" >/dev/null 2>&1 && return 0; sleep .2; done; return 1; }
t() { local n=$1; shift; if "$@" >/dev/null 2>&1; then ok "$n"; else no "$n"; fi; }
gone() { ! "$@" >/dev/null 2>&1; }
se() { osascript -e "tell application \"System Events\" to tell process \"claudible\" to $1" 2>&1; }
clickat() { osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const p={x:$1,y:$2}; for (const t of [5,1,2]) { \$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, t, p, 0)); delay(0.05); }"; }
mid() { se "get {position, size} of $1" | awk -F', ' '{print $1+$3/2, $2+$4/2}'; }
tray() { clickat $(mid "menu bar item 1 of menu bar (count of menu bars)") & sleep 1.5; }
menu() { tray; osascript -e "tell application \"System Events\" to keystroke \"$1\"" -e 'delay 0.3' -e 'tell application "System Events" to key code 36'; sleep 2; }
key() { osascript -e "tell application \"System Events\" to $1"; sleep ${2:-1}; }
pic() { local r; r=$(se 'get {position, size} of window 1' | awk -F', ' '{print $1-30","$2-30","$3+60","$4+60}'); screencapture -x -R"$r" "$T/$1.png"; sips -s format jpeg -s formatOptions 85 "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
C() { "$B" config get "$1"; }
cat > "$T/f.js" <<'J'
function run([name, act, nth]) { const p = Application('System Events').processes.byName('claudible'); let left = Number(nth || 0), out = 'not found';
  const get = (e, k) => { try { return e[k](); } catch (x) { return null; } };
  const walk = (e) => { for (const c of (get(e, 'uiElements') || [])) { const r = get(c, 'role');
      if (act === 'text' ? r === 'AXStaticText' && String(get(c, 'value')).includes(name) : ['AXButton','AXRadioButton','AXCheckBox','AXSwitch','AXIncrementor'].includes(r) && [get(c,'description'), get(c,'title'), get(c,'name')].some(n => n && (n === name || (name.endsWith('*') && n.startsWith(name.slice(0,-1)))))) {
        if (left-- === 0) { out = r + ' ' + get(c, 'value') + ' ' + get(c, 'title') + ' enabled=' + get(c, 'enabled'); if (act === 'press') c.actions.byName('AXPress').perform(); return true; } }
      if (walk(c)) return true; } return false; };
  for (const w of p.windows()) if (walk(w)) break; return out; }
J
press() { osascript -l JavaScript "$T/f.js" "$1" press "$2" 2>&1; sleep ${3:-1.2}; }
sees() { osascript -l JavaScript "$T/f.js" "$1" text | grep -q AXStaticText; }
has() { osascript -l JavaScript "$T/f.js" "$1" look | grep -q AX; }
pane() { press "$1" 0 1; eq "pane $1" "$(se 'get title of window 1')" "$1"; }
seed='{"model":"opus","hooks":{"Stop":[{"hooks":[{"type":"command","command":"/usr/bin/true"}]}]}}'
mkdir -p ~/.claude; echo "$seed" > ~/.claude/settings.json
"$B" menubar >"$T/log" 2>&1 & sleep 3
tray; screencapture -x "$T/m.png"; sips -Z 1400 -s format jpeg "$T/m.png" --out "$T/m.jpg" >/dev/null 2>&1; echo "PIC menu $(base64 -i "$T/m.jpg" | tr -d '\n')"
key 'key code 53'
menu "Settings"; w 5 test "$(se 'count of windows')" = 1
eq "one window" "$(se 'count of windows')" 1; eq "opens on General" "$(se 'get title of window 1')" General
if [ "$1" = voice ]; then
  osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to true'; sleep 1
  pane Voice; pic voice-dark
  press Download 0 4; pic downloading; t "progress shown" sees "Downloading"
  w 200 "$B" kokoro status; sleep 3; pic helper; t "asks for espeak-ng" sees "espeak-ng"
  press Install 0 1; for _ in $(seq 60); do sees espeak-ng || break; sleep 2; done; sleep 2; pic natural
  n1=$(C kokoro_voice); press Michael; eq "natural voice chosen" "$(C kokoro_voice)" am_michael; echo "was $n1, engine $(C engine)"
  press "Play a sample of Emma*" 0 1; pic natural-playing; t "natural sample plays" w 15 pgrep -x afplay
  osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to false'; sleep 2; pic natural-light
  for i in 1 2 3 4 5; do w 12 has "Stop the sample*" || break; sleep 2; has "Stop the sample*" || break; done; has "Stop the sample*" && no "Play comes back when the sample ends" || ok "Play comes back when the sample ends"
else
  t "not connected yet" sees "Not connected"; pic general-off
  press Connect; t "hooks added" test "$(grep -o 'claudible speak\|claudible stop' ~/.claude/settings.json | sort -u | wc -l | tr -d ' ')" = 2; t "says connected" sees Connected
  press "Open at Login"; t "login item on" test -f ~/Library/LaunchAgents/com.claudible.menubar.plist; press "Open at Login"; t "login item off" gone test -f ~/Library/LaunchAgents/com.claudible.menubar.plist
  press "Check Now" 0 3; t "all good" has "All Good"; pic general
  pane Voice; pic voice
  osascript -l JavaScript -e "const w=Application('System Events').processes.byName('claudible').windows[0]; const out=[]; const f=(e)=>{for(const c of e.uiElements()){ if(c.role()==='AXButton'&&out.length<14) out.push(JSON.stringify([c.title(),c.description(),c.name(),c.help(),c.attributes.name().join(' ')])); f(c)}}; f(w); out.slice(3,9).join('\n')"
  press "Play a sample of Samantha" 0 .5; t "sample plays" w 5 pgrep -x say; pic playing; eq "not chosen by playing" "$(C voice)" none
  press "Stop the sample of Samantha"; t "sample stops" w 3 gone pgrep -x say; t "Play is back" has "Play a sample of Samantha"
  press Samantha; eq "voice chosen" "$(C voice)" Samantha; press Fast; eq "speed chosen" "$(C speed)" fast
  "$B" config set speed slow >/dev/null; "$B" config set voice Fred >/dev/null; sleep 2; has "Slow" && osascript -l JavaScript "$T/f.js" Slow look; osascript -l JavaScript "$T/f.js" Fred look
  pane Reading; pic reading
  press "Short Summary"; eq "read mode" "$(C read_mode)" summary
  se 'get value of incrementors of group 1 of window 1'; osascript -l JavaScript -e "const w=Application('System Events').processes.byName('claudible').windows[0]; const f=(e)=>{for(const c of e.uiElements()){ if(c.role()==='AXIncrementor'){ c.buttons[0].actions.byName('AXPress').perform(); return true } if(f(c)) return true } return false}; f(w)"; sleep 1; eq "longer summary" "$(C summary_sentences)" 4; t "4 sentences" sees "4 sentences"
  press "Say when code is skipped"; eq "code notice off" "$(C code_notice)" false
  press "Save each conversation as a file"; eq "transcripts on" "$(C archive_enabled)" true
  mkdir -p ~/Desktop/notes; press "Choose…" 0 2; key 'keystroke "g" using {command down, shift down}'; key "keystroke \"$HOME/Desktop/notes\""; key 'key code 36' 1; screencapture -x "$T/c.png"; key 'key code 36' 2; eq "folder" "$(C archive_dir)" "$HOME/Desktop/notes"; pic reading-set
  pane Shortcuts; pic shortcuts
  press "Mute or unmute*" 0 .5; pic recording; key 'key code 46 using {control down, option down}'; t "old shortcut does not act while recording" gone test -f ~/.config/claudible/muted; eq "same keys again" "$(C shortcut_mute)" ctrl+alt+m
  press "Mute or unmute*" 0 .5; key 'key code 1 using {control down, option down}'; t "taken keys are refused" sees "already used"; pic taken; key 'keystroke "x"'; t "a bare letter is refused" sees "Not usable"; key 'key code 40 using {command down, shift down}'; eq "new keys" "$(C shortcut_mute)" shift+cmd+k
  key 'key code 40 using {command down, shift down}'; t "new shortcut works" test -f ~/.config/claudible/muted; key 'key code 40 using {command down, shift down}'; t "and again" gone test -f ~/.config/claudible/muted
  press "Repeat last reply*" 0 .5; key 'key code 53'; eq "Esc keeps" "$(C shortcut_repeat)" ctrl+alt+r; press "Repeat last reply*" 0 .5; key 'key code 51'; eq "Delete clears" "$(C shortcut_repeat)" off; pic shortcuts-set
  press "Stop reading*" 0 .5; pane General; key 'key code 40 using {command down, shift down}'; t "leaving the pane ends recording" test -f ~/.config/claudible/muted; "$B" unmute; pane Shortcuts
  press "Stop reading*" 0 .5; key 'keystroke "w" using command down'; eq "command W is a shortcut while recording" "$(C shortcut_stop)" cmd+w
  press "Restore Defaults"; eq "defaults" "$(C shortcut_stop) $(C shortcut_repeat) $(C shortcut_mute)" "ctrl+alt+s ctrl+alt+r ctrl+alt+m"
  pane Updates; press "Check Now" 0 4; pic updates; t "update answer" sees "newest version"; press "Check for updates automatically"; eq "auto check off" "$(C check_updates)" false
  key 'keystroke "w" using command down'; eq "cmd-W closes" "$(se 'count of windows')" 0; t "app still runs" pgrep -f 'claudible menubar$'
  osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to true'; sleep 1
  menu "Settings"; eq "reopens on the same pane" "$(se 'get title of window 1')" Updates; pic updates-dark; pane Shortcuts; pic shortcuts-dark; pane Reading; pic reading-dark; pane Voice; pic voice-dark; pane General; pic general-dark
  press "Uninstall…" 0 1.5; screencapture -x "$T/a.png"; sips -Z 1100 -s format jpeg "$T/a.png" --out "$T/a.jpg" >/dev/null; echo "PIC alert $(base64 -i "$T/a.jpg" | tr -d '\n')"
  key 'key code 53'; t "Cancel keeps it" pgrep -f 'claudible menubar$'; grep -c claudible ~/.claude/settings.json
  press "Uninstall…" 0 1.5; press Uninstall 0 4; t "app quits" gone pgrep -f 'claudible menubar$'; python3 -c 'import json,os,sys; sys.exit(json.load(open(os.path.expanduser("~/.claude/settings.json")))!=json.loads(sys.argv[1]))' "$seed" && ok "Claude's settings as before" || no "Claude's settings as before"; find ~/.config/claudible ~/.local/state/claudible -type f 2>/dev/null
fi
cat "$T/log"; tail -20 ~/.local/state/claudible/claudible.log 2>/dev/null; ls ~/Library/Logs/DiagnosticReports 2>/dev/null; exit 0
