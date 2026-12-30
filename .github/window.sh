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
menu() { clickat $(mid "menu bar item 1 of menu bar 1") & sleep 1.5; osascript -e "tell application \"System Events\" to keystroke \"$1\"" -e 'delay 0.3' -e 'tell application "System Events" to key code 36'; sleep 2; }
pic() { local r; r=$(se 'get {position, size} of window 1' | awk -F', ' '{print $1-30","$2-30","$3+60","$4+60}'); screencapture -x -R"$r" "$T/$1.png"; sips -s format jpeg -s formatOptions 85 "$T/$1.png" --out "$T/$1.jpg" >/dev/null; echo "PIC $1 $(base64 -i "$T/$1.jpg" | tr -d '\n')"; }
"$B" menubar >"$T/log" 2>&1 & sleep 3
clickat $(mid "menu bar item 1 of menu bar 1") & sleep 1.5; screencapture -x -R1400,0,520,420 "$T/m.png"; sips -s format jpeg "$T/m.png" --out "$T/m.jpg" >/dev/null; echo "PIC menu $(base64 -i "$T/m.jpg" | tr -d '\n')"
osascript -e 'tell application "System Events" to key code 53'; sleep 1
menu "Settings"
eq "one window" "$(se 'count of windows')" 1; eq "title" "$(se 'get title of window 1')" "Voice"
eq "in front" "$(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true')" claudible
se 'get entire contents of window 1' | tr ',' '\n' | head -60
pic light
cat > "$T/f.js" <<'J'
function run([name, act]) { const p = Application('System Events').processes.byName('claudible'); const w = p.windows[0];
  for (const e of w.entireContents()) { try { if ((e.description() === name || e.title() === name || e.name() === name) && ['AXButton','AXRadioButton'].includes(e.role())) { if (act) e.actions.byName('AXPress').perform(); return e.role()+' '+e.value(); } } catch (x) {} } return 'not found'; }
J
press() { osascript -l JavaScript "$T/f.js" "$1" press; }
press "Play a sample of Samantha"; t "sample plays" w 5 pgrep -x say; sleep 1; pic playing
eq "not chosen by playing" "$("$B" config get voice)" none
press "Stop the sample of Samantha"; t "sample stops" w 4 gone pgrep -x say
press Samantha; sleep 1; eq "voice chosen" "$("$B" config get voice)" Samantha
press Fast; sleep 1; eq "speed chosen" "$("$B" config get speed)" fast
"$B" config set speed slow >/dev/null; sleep 2; press none; pic chosen
osascript -e 'tell application "System Events" to keystroke "w" using command down'; sleep 1; eq "cmd-W closes" "$(se 'count of windows')" 0
t "app still runs" pgrep -f 'claudible menubar$'
osascript -e 'tell application "System Events" to tell appearance preferences to set dark mode to true'; sleep 2
menu "Settings"; pic dark
press Download; sleep 4; pic downloading
w 240 "$B" kokoro status; sleep 3; pic downloaded
HOMEBREW_NO_AUTO_UPDATE=1 brew install -q espeak-ng >/dev/null 2>&1; sleep 3; pic natural
cat "$T/log"; tail -20 ~/.local/state/claudible/claudible.log; ls ~/Library/Logs/DiagnosticReports 2>/dev/null
