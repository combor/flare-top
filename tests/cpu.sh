#!/usr/bin/env bash
# Measures flare-top's CPU use: runs `--demo` at 160x48 in a pseudo-terminal
# (util-linux script(1)) and reads its user and system time from /proc. Prints
# the share of one core and fails above the limit.
#
# Usage: tests/cpu.sh [binary] [seconds] [limit-percent]
set -euo pipefail

bin=$(realpath "${1:-target/release/flare-top}")
seconds=${2:-30}
limit=${3:-1.0}
work=$(mktemp -d)
spid=
cleanup() {
  [[ -n $spid ]] && kill "$spid" 2>/dev/null
  rm -rf "$work"
}
trap cleanup EXIT

mkfifo "$work/in"
exec {fd}<>"$work/in"
env TERM=xterm-256color script --quiet --return --flush --echo never \
  --command "stty cols 160 rows 48; exec $bin --demo" "$work/log" <&"$fd" >/dev/null 2>&1 &
spid=$!
sleep 2 # start-up and the demo's history backfill are not part of the steady state
if ! pid=$(pgrep -P "$spid"); then
  echo "flare-top is not running; its output was:" >&2
  cat -v "$work/log" >&2
  exit 1
fi

# utime + stime in clock ticks: fields 14 and 15 of /proc/PID/stat, counted
# after the "(comm)" field, which may contain spaces.
ticks() {
  local stat
  stat=$(<"/proc/$pid/stat")
  awk '{ print $12 + $13 }' <<<"${stat##*) }"
}

hz=$(getconf CLK_TCK)
start=$(ticks)
sleep "$seconds"
end=$(ticks)
printf q >&"$fd"

percent=$(awk -v t=$((end - start)) -v hz="$hz" -v s="$seconds" 'BEGIN { printf "%.2f", 100 * t / hz / s }')
echo "flare-top --demo at 160x48: ${percent}% of one core over ${seconds} s (limit ${limit}%)"
if ! awk -v p="$percent" -v l="$limit" 'BEGIN { exit !(p <= l) }'; then
  echo "above the limit" >&2
  exit 1
fi
