#!/usr/bin/env bash
# Measures the release build on a virtual screen and prints one line per number.
# Needs Xvfb, openbox, xdotool. Usage: scripts/measure.sh [program]
set -euo pipefail

cd "$(dirname "$0")/.."
app=${1:-target/release/aevora}
display=:${MEASURE_DISPLAY:-71}
work=$(mktemp -d)
started=()
cleanup() {
    for pid in "${started[@]}"; do kill "$pid" 2>/dev/null || true; done
    wait 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

Xvfb "$display" -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 &
started+=($!)
sleep 1
export DISPLAY=$display
openbox >/dev/null 2>&1 &
started+=($!)
sleep 0.5

median() { sort -n | awk '{v[NR]=$1} END {if (NR) printf "%.1f", (NR%2) ? v[(NR+1)/2] : (v[NR/2]+v[NR/2+1])/2; else printf "none"}'; }
worst() { sort -n | awk '{v[NR]=$1} END {if (NR) printf "%.1f", v[int(NR*0.95+0.999)]; else printf "none"}'; }

mkdir -p "$work/config"
echo '{"welcomed": true, "window": [1280, 800]}' >"$work/config/config.json"

launch() {
    AEVORA_MEASURE=1 AEVORA_CONFIG_DIR="$work/config" AEVORA_WORKSPACE="$1" stdbuf -oL "$app" >"$2" 2>"$work/errors" &
    pid=$!
    started+=("$pid")
    for _ in $(seq 1000); do grep -q "^window" "$2" 2>/dev/null && return; sleep 0.01; done
    echo "The window did not open:" >&2
    cat "$work/errors" >&2
    exit 1
}
close() {
    # A window that has just been drawn may not have the keyboard yet.
    for _ in $(seq 50); do [ "$(xdotool getwindowfocus getwindowpid 2>/dev/null)" = "$pid" ] && break; sleep 0.05; done
    xdotool key ctrl+q
    for _ in $(seq 100); do kill -0 "$pid" 2>/dev/null || return 0; sleep 0.05; done
    echo "The window did not close." >&2
    exit 1
}
memory() {
    awk '/^[0-9a-f]+-/{driver = /libLLVM|libgallium|_dri\.so|libGLX_|libnvidia/}
        /^Rss:/{r+=$2; if (driver) d+=$2} /^Private_/{u+=$2} /^Anonymous:/{a+=$2}
        END {printf "resident %.0f MB, of it %.0f MB files of the graphics driver; private %.0f MB, heap and stacks %.0f MB", r/1024, d/1024, u/1024, a/1024}' "/proc/$pid/smaps"
}
ticks() { awk '{print $14 + $15}' "/proc/$pid/stat"; }

echo "program $(stat -c %s "$app" | awk '{printf "%.1f MB", $1/1048576}')"

# As after a restart of the computer: nothing of the program is in memory. Needs root.
if [ -w /proc/sys/vm/drop_caches ]; then
    launch "$work/empty" "$work/first"
    close
    for run in 1 2 3; do
        sync
        echo 3 >/proc/sys/vm/drop_caches
        begin=$(date +%s%N)
        launch "$work/empty" "$work/first"
        echo $((($(date +%s%N) - begin) / 1000000)) >>"$work/cold"
        sleep 0.5
        close
    done
    echo "start with nothing cached: $(median <"$work/cold") ms until the first frame is seen (median of 3)"
fi

for run in 1 2 3 4 5; do
    launch "$work/empty" "$work/start-$run"
    sleep 0.5
    close
done
echo "start, empty workspace: $(cat "$work"/start-* | awk '/^window/{print $2}' | median) ms to the first frame (median of 5)"

launch "$work/empty" "$work/idle"
sleep 3
echo "memory, empty workspace: $(memory)"
before=$(ticks)
sleep 10
echo "idle: $(($(ticks) - before)) of 1000 processor ticks in 10 s"
close

cargo build -q --release -p core-model --example seed --example speed
target/release/examples/seed "$work/large" >"$work/seed"
echo "large workspace: $(cat "$work/seed"), $(du -sm "$work/large" | cut -f1) MB on disk"
for run in 1 2 3 4 5; do
    launch "$work/large" "$work/large-$run"
    sleep 0.5
    close
done
echo "start, large workspace: $(cat "$work"/large-[1-5] | awk '/^window/{print $2}' | median) ms to the first frame (median of 5)"

launch "$work/large" "$work/use"
sleep 2
echo "memory, large workspace: $(memory)"
xdotool key ctrl+n
sleep 1
xdotool type "Measured"
xdotool key Return
sleep 0.5
lines=$(wc -l <"$work/use")
xdotool type --delay 30 "The quick brown fox writes a longer line so that there is something to measure here."
sleep 0.5
typing=$(tail -n +$((lines + 1)) "$work/use" | awk '/^frame/{print $2}')
echo "typing in a note: $(echo "$typing" | median) ms per frame, 95 of 100 under $(echo "$typing" | worst) ms"

xdotool key ctrl+k
sleep 0.4
xdotool type --delay 30 "Large canvas"
sleep 0.6
xdotool key Return
sleep 2
moving() {
    lines=$(wc -l <"$work/use")
    for button in 5 4; do xdotool click --repeat 40 --delay 25 "$button"; done
    sleep 0.3
    frames=$(tail -n +$((lines + 1)) "$work/use" | awk '/^frame/{print $2}')
    echo "moving over the canvas, $1: $(echo "$frames" | median) ms per frame, 95 of 100 under $(echo "$frames" | worst) ms"
}
xdotool mousemove 900 500 key shift+1
sleep 1
moving "all objects in view"
xdotool key ctrl+0
sleep 1
moving "at 100 %"
echo "memory, canvas open: $(memory)"
if [ -n "${MEASURE_PICTURE:-}" ]; then import -window root "$MEASURE_PICTURE" 2>/dev/null || true; fi
close

target/release/examples/speed "$work/large"
