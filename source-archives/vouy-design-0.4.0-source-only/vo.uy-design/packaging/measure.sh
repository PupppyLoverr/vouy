#!/usr/bin/env bash
# Measures program size, time to the first window and memory on Linux.
#
#   packaging/measure.sh PROGRAM [FILE.vouydesign]
#
# With MAX_PSS_KB set it fails when the memory is larger. Needs Xvfb and xwininfo. The window opens on a screen of its own, with an empty settings folder.
# The time includes loading the graphics driver, and the memory includes that driver.
# For the time of single actions: cargo test --release -p vouy-design-core --test speed -- --ignored --nocapture
set -euo pipefail

program=$(realpath "${1:?usage: measure.sh PROGRAM [FILE]}")
file=${2:+$(realpath "$2")}
runs=${RUNS:-3}
rest=${REST:-14}
home=$(mktemp -d)
started=()
stop() {
  for p in "${started[@]}"; do kill "$p" 2>/dev/null || true; done
  rm -rf "${home:?}"
}
trap stop EXIT

Xvfb -displayfd 3 -screen 0 1440x900x24 3>"$home/screen" >/dev/null 2>&1 &
started+=($!)
for _ in $(seq 100); do [ -s "$home/screen" ] && break; sleep 0.05; done
DISPLAY=:$(cat "$home/screen")
export DISPLAY
unset WAYLAND_DISPLAY

echo "program: $(stat -c %s "$program") bytes"
for run in $(seq "$runs"); do
  mkdir -p "$home/$run"
  from=$(date +%s%N)
  VOUY_DESIGN_HOME="$home/$run" "$program" ${file:+"$file"} >"$home/log" 2>&1 &
  p=$!
  started+=("$p")
  shown=
  for _ in $(seq 1000); do
    if xwininfo -root -tree 2>/dev/null | grep -qi "vo.uy design"; then shown=yes; break; fi
    kill -0 "$p" 2>/dev/null || { cat "$home/log" >&2; exit 1; }
    sleep 0.01
  done
  [ -n "$shown" ] || { echo "no window came up" >&2; exit 1; }
  took=$((($(date +%s%N) - from) / 1000000))
  sleep "$rest"
  ticks() { awk '{print $14 + $15}' "/proc/$p/stat"; }
  before=$(ticks)
  sleep 5
  kb() { awk -v k="$1:" '$1 == k {print $2}' "/proc/$p/smaps_rollup"; }
  pss=$(kb Pss)
  [ -z "${MAX_PSS_KB:-}" ] || [ "$pss" -le "$MAX_PSS_KB" ] || { echo "PSS $pss kB is over $MAX_PSS_KB kB" >&2; exit 1; }
  echo "run $run: window after $took ms, RSS $(kb Rss) kB, PSS $(kb Pss) kB, own memory $(kb Anonymous) kB, $(awk '/^Threads/ {print $2}' "/proc/$p/status") threads, $(($(ticks) - before)) ticks of work in 5 s of rest"
  kill "$p"
  wait "$p" 2>/dev/null || true
done
