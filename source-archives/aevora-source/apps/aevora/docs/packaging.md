# Packaging

The version is in `Cargo.toml` of the workspace. One program is all there is to ship: fonts, icons and the Zig library are inside it.

## Linux

```sh
packaging/linux/package.sh
```

It builds the release and writes to `target/package`:

- `aevora-<version>-linux-<arch>.tar.gz` with `bin/` and `share/`, to unpack into `~/.local` or `/usr/local`
- `aevora_<version>_<arch>.deb`, when `dpkg-deb` is installed

Both hold the program, the desktop entry, icons in five sizes and as SVG, the README and these documents, the license of the app and the licenses of all libraries, fonts and icons. The script needs Node for the list of licenses.

The program links to the C library of the machine that builds it. Build on the oldest system you want to support. It loads OpenGL 2.1 or newer (`libgl1`, `libegl1`), the keyboard (`libxkbcommon0`, `libxkbcommon-x11-0`) and, on X11, `libx11-6`, `libx11-xcb1`, `libxcursor1` and `libxi6` when it starts, and does not start without them. The `.deb` names them, but `ldd` does not. File dialogs go through `xdg-desktop-portal`. Without it, the app asks for a path in its own window.

## Windows

```sh
packaging/windows/package.sh
```

It builds on Linux with MinGW-w64 (`gcc-mingw-w64-x86-64`, `zip`, and `rustup target add x86_64-pc-windows-gnu`) and writes `target/package/aevora-<version>-windows-x86_64.zip`: `aevora.exe`, a short read-me and the licenses. There is nothing to install. The program needs only files that Windows 10 and 11 have.

`crates/desktop/build.rs` makes the icon file from `packaging/icons` and gives it to the program with `windres`, together with the version and a manifest for sharp text on every screen and long paths. Without `windres` the build goes on with a warning, and the program has no icon. `WINDRES` names another one.

The program is one with a window, so no terminal opens with it. A command such as `aevora status` borrows the terminal it was typed in, but the terminal does not wait for it. Pipes work as everywhere, so agents need nothing special. Closing that terminal later leaves an open window alone. To wait in PowerShell, write `.\aevora.exe status | Out-Host`.

Windows shows a reminder only from a sender it knows, so before the first one the app writes its name to `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\uy.vo.aevora`. That is all it keeps outside its folders.

## macOS

```sh
packaging/macos/package.sh             # for this Mac
packaging/macos/package.sh universal   # for Apple chips and Intel
```

It has to run on a Mac with Xcode's command line tools and, for `universal`, both Rust targets (`aarch64-apple-darwin`, `x86_64-apple-darwin`). It writes `target/package/aevora-<version>-macos-<arch>.dmg` with `Aevora.app`, signed ad hoc. **The script and the app have not been run on a Mac yet.**

## What is still missing

| | Windows | macOS |
| --- | --- | --- |
| Trust | Not signed, so SmartScreen warns at the first start | Not notarized, so the first start has to be allowed in System Settings |
| Install | No installer and no entry in the start menu | |
| Check | A real Windows: so far only Wine, with software drawing. Reminders, scaling, input methods, file dialogs, virus scanners | Everything |

## Before a release

1. `cargo test --workspace` and `cargo clippy --workspace --all-targets` without a warning.
2. `scripts/measure.sh`, and put the numbers in [performance](performance.md).
3. The package scripts. Then unpack the archive into an empty folder, start the program from there with `AEVORA_WORKSPACE` and `AEVORA_CONFIG_DIR` set to new folders.
4. Open a workspace that the version before wrote.
