#!/usr/bin/env bash
# Runs flare-top in a pseudo-terminal with util-linux script(1) and checks that
# every way out restores the terminal exactly once: q, SIGTERM, NO_COLOR, a
# panic on the UI thread and a panic on another thread. The panics use the
# FLARE_TOP_CRASH switch, which exists only in debug builds.
#
# Usage: tests/pty.sh [path/to/debug/flare-top]
set -euo pipefail

bin=$(realpath "${1:-target/debug/flare-top}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

esc=$'\e'
enter="${esc}[?1049h"
leave="${esc}[?1049l"
tail_after_leave="${esc}[?25h${esc}[0m"

name=
out=
spid=
fd=
code=
failures=0

fail() {
  echo "FAIL [$name] $*" >&2
  failures=$((failures + 1))
}

# wait_for FILE TEXT: succeeds once FILE contains TEXT; gives up after 5 s.
wait_for() {
  local _
  for _ in $(seq 50); do
    grep -aqF -- "$2" "$1" 2>/dev/null && return 0
    sleep 0.1
  done
  return 1
}

# start NAME [VAR=value...]: runs flare-top under script(1) and waits for the
# first frame. The input FIFO stays open so script(1) never reads end of input.
start() {
  name=$1
  shift
  out="$work/$name.log"
  mkfifo "$work/$name.in"
  exec {fd}<>"$work/$name.in"
  env TERM=xterm-256color "$@" script --quiet --return --flush --echo never \
    --command "stty cols 100 rows 30; exec $bin" "$out" <&"$fd" >/dev/null 2>&1 &
  spid=$!
  # script(1) gives the pseudo-terminal no size when its input is not a
  # terminal, so the command sets one. CONNECTING appears only in a drawn frame.
  if ! wait_for "$out" "$enter" || ! wait_for "$out" "CONNECTING"; then
    fail "no first frame"
  fi
}

# finish: waits up to 5 s for flare-top to exit and sets code.
finish() {
  local _
  for _ in $(seq 50); do
    kill -0 "$spid" 2>/dev/null || break
    sleep 0.1
  done
  if kill -0 "$spid" 2>/dev/null; then
    pkill -KILL -P "$spid" || true
    kill -KILL "$spid" 2>/dev/null || true
    fail "did not exit"
  fi
  code=0
  wait "$spid" || code=$?
  exec {fd}>&-
}

app_pid() {
  pgrep -P "$spid"
}

# The output from the first frame to the last leave of the alternate screen.
on_screen() {
  local text
  text=$(<"$out")
  text=${text#*"$enter"}
  printf '%s' "${text%"$leave"*}"
}

# The output after the last leave of the alternate screen, without script(1)'s footer.
after_leave() {
  local text
  text=$(<"$out")
  text=${text##*"$leave"}
  printf '%s' "${text%%Script done on*}"
}

check_exit() {
  [[ $code == "$1" ]] || fail "exit code $code, expected $1"
}

check_restored_once() {
  local leaves
  leaves=$({ grep -aoF -- "$leave" "$out" || true; } | wc -l)
  [[ $leaves == 1 ]] || fail "left the alternate screen $leaves times"
}

check_clean_tail() {
  local text
  text=$(after_leave)
  text=${text//[$'\r\n ']/}
  [[ $text == "$tail_after_leave" ]] || fail "unexpected output after restoring: $(printf '%q' "$text")"
}

report() {
  if [[ $failures == "$1" ]]; then
    echo "ok   [$name]"
  fi
}

before=$failures
start quit-key
printf q >&"$fd"
finish
check_exit 0
check_restored_once
check_clean_tail
report "$before"

before=$failures
start sigterm
kill -TERM "$(app_pid)" || fail "flare-top is not running"
finish
check_exit 0
check_restored_once
check_clean_tail
report "$before"

before=$failures
start no-color NO_COLOR=1
printf q >&"$fd"
finish
check_exit 0
check_restored_once
grep -aqF -- "${esc}[;m" "$out" && fail "an empty-parameter reset (ESC[;m) cancels bold and reverse"
report "$before"

before=$failures
start ui-panic FLARE_TOP_CRASH=ui
finish
check_exit 101
check_restored_once
grep -aqF "panicked at" <<<"$(on_screen)" && fail "panic text was written onto the alternate screen"
grep -aqF "crash test on the UI thread" <<<"$(after_leave)" || fail "the panic message is missing after restoring"
report "$before"

before=$failures
start thread-panic FLARE_TOP_CRASH=thread
# ratatui sends only changed cells, so the blank cells between words never appear;
# look for the thread name, which has no spaces.
wait_for "$out" "crash-test" || fail "the hint bar does not show the worker panic"
kill -TERM "$(app_pid)" || fail "flare-top is not running"
finish
check_exit 0
check_restored_once
check_clean_tail
grep -aqF "panicked at" <<<"$(on_screen)" && fail "the default panic hook wrote onto the alternate screen"
report "$before"

if ((failures > 0)); then
  echo "$failures check(s) failed" >&2
  exit 1
fi
