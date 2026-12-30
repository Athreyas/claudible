#!/usr/bin/env bash
# Acceptance checks for the spec section 8 success criteria.
#
# Safe by construction: every file lives under a mktemp -d scratch directory
# (CLAUDIBLE_HOME / CLAUDE_HOME point there), `say` is a fake script that only
# records its arguments, and nothing touches your real home. The script itself
# makes no network requests, but if the release binary is missing it runs
# `cargo build --release --locked`, which downloads ONNX Runtime at build time.
#
# Criteria that need a human (listening to audio, clicking the menu bar, the
# real Kokoro download) are NOT covered here; see "What has been tested" in docs/guide.md.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

scratch="$(mktemp -d)"
cleanup() {
  # Make sure no fake-say or speaker survives, then delete the scratch dir.
  pkill -f "$scratch" 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

export CLAUDIBLE_HOME="$scratch/home"
export CLAUDE_HOME="$scratch/claude"
mkdir -p "$CLAUDIBLE_HOME" "$CLAUDE_HOME" "$scratch/bin"

# Fake `say`: record one block per call (all args, one per line), then optionally
# wait so a reading is "in progress" for the stop check.
cat > "$scratch/bin/say" <<FAKE
#!/bin/sh
{ printf '%s\n' "--- call"; for a in "\$@"; do printf '%s\n' "\$a"; done; cat; echo; } >> "$scratch/say.log"
if [ -f "$scratch/say.slow" ]; then sleep 20; fi
FAKE
chmod +x "$scratch/bin/say"
export CLAUDIBLE_TEST_TOOLS="$scratch/bin"

bin="$root/target/release/claudible"
# Set ACCEPTANCE_REBUILD=1 to force a fresh release build (otherwise an existing
# target/release/claudible is reused, even if it is older than the source).
if [ ! -x "$bin" ] || [ "${ACCEPTANCE_REBUILD:-0}" = "1" ]; then
  echo "Building the release binary..."
  cargo build --release --locked
fi
echo "Testing binary: $bin (modified $(stat -f '%Sm' -t '%Y-%m-%d %H:%M:%S' "$bin"))"

fails=0
pass() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s\n' "$1"; fails=$((fails + 1)); }
check() { # check "<criterion>" <command...>
  local name="$1"; shift
  if "$@"; then pass "$name"; else fail "$name"; fi
}

wait_for() { # wait_for <seconds> <command...>: poll until the command succeeds
  local n=$(($1 * 10)); shift
  while [ "$n" -gt 0 ]; do
    if "$@"; then return 0; fi
    sleep 0.1; n=$((n - 1))
  done
  return 1
}

# ---------------------------------------------------------------------------
# 1. setup then uninstall leaves settings.json semantically identical.
#    `setup` is interactive, so this runs through the library with a scripted
#    prompter (tests/acceptance.rs), on fixture settings files in temp dirs.
# ---------------------------------------------------------------------------
check "1. setup then uninstall leaves settings.json semantically identical" \
  cargo test --quiet --test acceptance

# ---------------------------------------------------------------------------
# 2. Config round trip through the CLI.
# ---------------------------------------------------------------------------
config_roundtrip() {
  "$bin" config set speed fast &&
    [ "$("$bin" config get speed)" = "fast" ] &&
    "$bin" config set read_mode summary &&
    [ "$("$bin" config get read_mode)" = "summary" ] &&
    ! "$bin" config set speed warp 2>/dev/null &&
    [ "$("$bin" config get speed)" = "fast" ] &&
    [ -f "$CLAUDIBLE_HOME/.config/claudible/config.toml" ]
}
check "2. config set/get round-trips and rejects bad values" config_roundtrip
"$bin" config set speed normal >/dev/null
"$bin" config set read_mode final-answer >/dev/null

# ---------------------------------------------------------------------------
# 3. mute/unmute change the flag file the menu bar reads.
# ---------------------------------------------------------------------------
flag="$CLAUDIBLE_HOME/.config/claudible/muted"
mute_flag() {
  "$bin" mute && [ -e "$flag" ] && "$bin" unmute && [ ! -e "$flag" ] &&
    [ "$("$bin" toggle)" = "muted" ] && [ -e "$flag" ] &&
    [ "$("$bin" toggle)" = "unmuted" ] && [ ! -e "$flag" ]
}
check "3. mute/unmute/toggle change the flag file the menu bar reads" mute_flag

# ---------------------------------------------------------------------------
# 4. A reply full of code, commands and paths is spoken without them.
# ---------------------------------------------------------------------------
transcript="$scratch/transcript.jsonl"
python3 -I - "$transcript" <<'PY'
import json, sys
reply = """I fixed the parser bug. The fix was a missing bounds check.

```rust
fn parse(input: &str) -> usize { input.len() }
```

The change is in `src/parser/mod.rs` and also touches src/lib.rs:42 and ./scripts/run.sh.

$ cargo test --all

| file | change |
|------|--------|
| src/main.rs | added |

Run `cargo build` and then see https://example.com/docs/page for details.

All tests pass now."""
rows = [
    {"type": "user", "message": {"role": "user", "content": "Fix the parser bug."}},
    {"type": "assistant", "message": {"role": "assistant", "content": [{"type": "text", "text": reply}]}},
]
open(sys.argv[1], "w").write("\n".join(json.dumps(r) for r in rows) + "\n")
PY
hook_json="{\"transcript_path\":\"$transcript\",\"session_id\":\"acc1\",\"cwd\":\"$scratch\"}"

: > "$scratch/say.log"
echo "$hook_json" | "$bin" speak
# `speak` detaches; wait for the fake say to have recorded the reply.
wait_for 10 grep -q "parser bug" "$scratch/say.log" || true

spoken_clean() {
  [ -s "$scratch/say.log" ] || { echo "  nothing was spoken" >&2; return 1; }
  # The spoken text is the last argument of each call (after `--`).
  if grep -v -e '^--- call$' "$scratch/say.log" | grep -q -e '/' -e '`' -e 'src' ; then
    echo "  a spoken chunk contains a path or backtick:" >&2
    grep -n -e '/' -e '`' -e 'src' "$scratch/say.log" >&2
    return 1
  fi
  grep -q "parser bug" "$scratch/say.log" && grep -q "All tests pass" "$scratch/say.log"
}
check "4. code, commands and paths are not spoken; prose is" spoken_clean

# Muted: the same hook records nothing new.
"$bin" mute
: > "$scratch/say.log"
echo "$hook_json" | "$bin" speak
sleep 1
check "4b. muted hook speaks nothing" test ! -s "$scratch/say.log"
"$bin" unmute

# ---------------------------------------------------------------------------
# 5. `claudible stop` ends a reading in progress.
# ---------------------------------------------------------------------------
touch "$scratch/say.slow"
: > "$scratch/say.log"
echo "$hook_json" | "$bin" speak
pidfile="$CLAUDIBLE_HOME/.local/state/claudible/speaking.pid"
wait_for 10 test -s "$pidfile" || true
speaker_pid="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["pid"])' "$pidfile" 2>/dev/null || echo 0)"
stop_works() {
  [ "$speaker_pid" -gt 1 ] && kill -0 "$speaker_pid" 2>/dev/null || { echo "  no speaker running before stop" >&2; return 1; }
  "$bin" stop
  wait_for 5 bash -c "! kill -0 $speaker_pid 2>/dev/null" || { echo "  speaker still alive after stop" >&2; return 1; }
  [ ! -e "$pidfile" ]
}
check "5. stop ends a reading in progress" stop_works
rm -f "$scratch/say.slow"

# ---------------------------------------------------------------------------
# 6. doctor exit codes: failing on a bare scratch home, passing when wired up.
# ---------------------------------------------------------------------------
doctor_fails_when_unset() { ! "$bin" doctor >/dev/null 2>&1; }
check "6a. doctor exits non-zero when hooks are missing" doctor_fails_when_unset

cat > "$CLAUDE_HOME/settings.json" <<JSON
{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"$bin speak"}]}],
          "UserPromptSubmit":[{"hooks":[{"type":"command","command":"$bin stop"}]}]}}
JSON
doctor_passes_when_wired() { "$bin" doctor >"$scratch/doctor.out" 2>&1 || { cat "$scratch/doctor.out" >&2; return 1; }; }
check "6b. doctor exits zero when hooks are installed" doctor_passes_when_wired

# ---------------------------------------------------------------------------
echo
if [ "$fails" -eq 0 ]; then
  echo "All acceptance checks passed."
else
  echo "$fails acceptance check(s) FAILED."
  exit 1
fi
