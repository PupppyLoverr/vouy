#!/usr/bin/env bash
# Fails when this code is more than a tenth slower or larger in memory than an earlier commit.
# Both are measured on this machine, which should be doing nothing else.
#
#   packaging/gate.sh [COMMIT]
set -euo pipefail

cd "$(dirname "$0")/.."
base=${1:-HEAD~1}
top=$(git rev-parse --show-toplevel)
inside=$(git rev-parse --show-prefix)
work=$(mktemp -d)
trap 'git -C "$top" worktree remove --force "$work/base" 2>/dev/null || true; rm -rf "${work:?}"' EXIT
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export VOUY_GATE="$work/before.json"
gate() { cargo test --release -p vouy-design-core --test gate -- --ignored --nocapture; }

git -C "$top" worktree add --detach "$work/base" "$base" >/dev/null
cp crates/core/tests/gate.rs "$work/base/${inside}crates/core/tests/gate.rs"
echo "== $base"
(cd "$work/base/$inside" && gate)
echo "== now"
gate
