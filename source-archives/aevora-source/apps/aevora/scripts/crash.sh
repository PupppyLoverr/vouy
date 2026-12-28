#!/usr/bin/env bash
# Kills a program that changes a workspace, at random moments, and checks that nothing that was saved is lost.
# Usage: scripts/crash.sh [workspaces]. Each one is killed three times.
set -uo pipefail

cd "$(dirname "$0")/.."
cargo build --quiet -p core-model --example crash || exit 1
program=${CARGO_TARGET_DIR:-target}/debug/examples/crash
work=$(mktemp -d)
bad=0
total=${1:-20}
for number in $(seq "$total"); do
    folder=$work/$number
    for kill in 1 2 3; do
        "$program" run "$folder" "$folder.ledger" $((RANDOM * 10 + kill)) &
        sleep "0.$(printf %03d $((RANDOM % 700 + 40)))"
        { kill -9 $! && wait $!; } 2>/dev/null
        if ! "$program" check "$folder" "$folder.ledger" >"$folder.out" 2>&1; then
            bad=$((bad + 1))
            cat "$folder.out"
            cp -r "$folder" "$folder.kill-$kill"
        fi
    done
    rm -rf "$folder"
done
echo "$((total * 3)) kills, $bad with a problem"
if [ "$bad" -gt 0 ]; then echo "What was left is in $work"; exit 1; fi
rm -rf "$work"
