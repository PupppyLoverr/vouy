#!/bin/bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
core="$root/mobile/core"
out="$root/mobile/ios/Core"
platform="${PLATFORM_NAME:-${1:-iphonesimulator}}"

case "$platform" in
  iphoneos) target=aarch64-apple-ios ;;
  *) target=aarch64-apple-ios-sim; platform=iphonesimulator ;;
esac

found="$(command -v cargo || true)"
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:${found:+$(dirname "$found"):}/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
clean() { env -i HOME="$HOME" PATH="$PATH" USER="${USER:-runner}" IPHONEOS_DEPLOYMENT_TARGET=26.0 ${DEVELOPER_DIR:+DEVELOPER_DIR="$DEVELOPER_DIR"} ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} "$@"; }

stamp="$out/$platform/stamp"
sum="$( (cd "$core" && find src icons Cargo.toml Cargo.lock build.rs ../../LICENSE ../../app/assets/icons ../../app/assets/fonts ../../app/assets/licenses -type f -print0 | sort -z | xargs -0 shasum) | shasum | cut -d' ' -f1)"
if [[ -f "$stamp" && "$(cat "$stamp")" == "$sum" && -f "$out/vouy_core.swift" && -f "$out/$platform/libvouy_mobile.a" ]]; then
  exit 0
fi

command -v cargo >/dev/null || { echo "error: cargo was not found. Install Rust from https://rustup.rs" >&2; exit 1; }
clean rustup target add "$target" >/dev/null 2>&1 || true
cd "$core"
clean cargo build --release --lib --target "$target"
clean cargo build --features bindgen --bin uniffi-bindgen

lib="$core/target/$target/release/libvouy_mobile.a"
gen="$(mktemp -d)"
clean "$core/target/debug/uniffi-bindgen" generate --library "$lib" --language swift --out-dir "$gen" --no-format

mkdir -p "$out/include" "$out/$platform"
cp "$gen/vouy_coreFFI.h" "$out/include/vouy_coreFFI.h"
cp "$gen/vouy_coreFFI.modulemap" "$out/include/module.modulemap"
if ! cmp -s "$gen/vouy_core.swift" "$out/vouy_core.swift"; then
  cp "$gen/vouy_core.swift" "$out/vouy_core.swift"
fi
cp "$lib" "$out/$platform/libvouy_mobile.a"
rm -rf "$gen"
echo "$sum" > "$stamp"
