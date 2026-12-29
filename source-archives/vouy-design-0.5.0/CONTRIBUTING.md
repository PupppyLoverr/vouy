# Contributing

## Set up

You need Rust 1.100.1 (rustup reads `rust-toolchain.toml`) and Zig 0.17.1 in `PATH`. On Debian and Ubuntu also:

```sh
sudo apt install build-essential clang cmake pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libvulkan-dev libx11-xcb-dev libxcb1-dev libfontconfig1-dev libfreetype6-dev
```

```sh
cargo run
```

### Windows packages on Linux

```sh
sudo apt install gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64 nsis wine wine64 zip unzip curl python3-pil poppler-utils
rustup target add x86_64-pc-windows-gnu
packaging/windows/build-from-linux.sh
packaging/windows/test_with_wine.py target/release/vouy-design
```

- gpui wants its shaders compiled beforehand. The script runs the shader compiler of Microsoft, `d3dcompiler_47.dll`, under Wine. It takes the file from an Electron release and checks its hash, or uses the one that `D3DCOMPILER_DLL` names. The file is not part of the packages.
- `packaging/windows/vouy-design.manifest` replaces the manifest of gpui. It adds long paths and UTF-8.
- The test installs into a new Wine folder, runs the command line and the tools, and removes the app again. With a Linux build as argument it also compares the exports. It does not open the window.
- The tests of `crates/core` run under Wine with `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine`, `LC_ALL=C.UTF-8` and the settings of `build-from-linux.sh`. One fails there: `only_one_of_many_creates_a_file_and_readers_never_see_half`, because Wine does not replace a file that is read without a pause. The tests of `app` run there too once Wine has an `icuuc.dll`. `add_icu` in `packaging/windows/test_with_wine.py` makes a stand-in.
- Plain Wine can not show the window. Wine 12 still lacks swap chains for DirectComposition, DirectManipulation, and font sets by family name, which gpui needs. The first is avoided with `GPUI_DISABLE_DIRECT_COMPOSITION=1`. The other two were filled in by hand for one test, and then the window drew and worked.

## Before you send a change

```sh
cargo fmt -p vouy-design -p vouy-design-agents -p vouy-design-core -p vouy-design-kernel --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd zig && zig fmt --check . && zig build test)
```

To look at the window without a screen, name a folder for pictures of all panels. This needs a Vulkan driver, also one that runs on the CPU:

```sh
VOUY_DESIGN_SHOTS=/tmp/shots cargo test -p vouy-design picture
```

`VOUY_DESIGN_SAMPLE=/tmp/sample.vouydesign cargo test -p vouy-design-core --test everything` writes a design that uses every feature. After a change to the renderer, measure it:

```sh
cargo test --release -p vouy-design-core --test speed -- --ignored --nocapture
```

After a change to the web page of a prototype, play it in a browser. This needs Node with Playwright and its Chromium:

```sh
cargo test -p vouy-design-core --test prototype -- --ignored
```

After a change to how agents are started, check that they still have the design tools only. This needs the programs of the agents in `PATH`:

```sh
cargo build -p vouy-design-agents --examples --bins
python3 crates/agents/tests/lock.py target/debug/examples/probe claude-code codex opencode pi grok
```

After a change to `Cargo.lock`, write the notices of the Rust crates again and check them. This needs Python 3 and downloads the crates of all systems:

```sh
packaging/third_party.py
packaging/third_party.py --check   # fails when THIRD-PARTY.txt is out of date
```

## Where things go

- A change to a document is a method on `Editor` in `crates/core/src/ops`. It is one undo step, checks its input and has a test. The window and the MCP tools both call it.
- `crates/core` knows nothing about windows. `app` holds no document logic.
- `crates/agents` starts agents and serves the open document to them. It knows nothing about windows either.
- Zig code is a pure function that works in buffers of the caller. Export it in `zig/src/kernel.zig`, wrap it in `crates/kernel`, and test it on both sides.
- Change `vendor/desigma` only when it can not be done outside. List the change in `vendor/desigma/UPSTREAM.md`.
- A change to the file format needs a new `FORMAT_VERSION` and a test that opens a file of the old version.
- A change to the command line or `install.json` that vo.uy uses follows `docs/INTEGRATION.md`.

## Style

- Few comments. A comment says why, not what.
- Text in the app is short and plain, in sentence case, without em dashes.
- No control without a function behind it.
- New fonts, icons or code by others need a compatible license, its text in the repository and a line in `NOTICE`. Rust crates go into `THIRD-PARTY.txt` through the script above.

Contributions are licensed under AGPL-3.0-or-later. Changes in `vendor/desigma` keep MIT OR Apache-2.0.
