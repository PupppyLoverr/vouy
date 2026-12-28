# Building

You need Rust 1.98 or newer, a C compiler, and the video libraries that a script builds once. The first build takes a while, because everything is compiled from source.

```bash
scripts/build-ffmpeg.sh
cargo build --release -p vv-desktop
```

This gives one program, `target/release/vouy-video`. Without arguments it opens the window. With a command it works in the terminal: `vouy-video mcp` is the server for agents, `vouy-video help` lists the rest.

`--profile compact` in place of `--release` builds what is shipped: the smallest program, in `target/compact`. It takes longer.

To build only the parts without a window, for a server without screen libraries: `cargo build --release -p vv-cli` gives `vouy-video-mcp`.

## Linux

Debian and Ubuntu:

```bash
sudo apt install build-essential cmake nasm pkg-config clang lld libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libvulkan1
```

The window needs a Vulkan driver. Without a graphics card, `mesa-vulkan-drivers` has one that runs on the processor.

Packages (tar.xz, .deb and AppImage, in `dist`):

```bash
scripts/package-linux.sh
```

## Windows

From Linux, with the MinGW tools:

```bash
sudo apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 nsis zip
```

```bash
rustup target add x86_64-pc-windows-gnu
```

```bash
scripts/package-windows.sh
```

This makes a portable zip and an installer. On Windows itself, the job in `.github/workflows/vouy-video.yml` shows the steps with Microsoft's compiler.

GPUI compiles its shaders with a tool that only runs on Windows. That is why the finished shaders are in `packaging/windows/shaders`. The script stops when they do not belong to the GPUI version in `Cargo.lock`.

## macOS

On a Mac with Xcode's command line tools:

```bash
brew install cmake nasm pkg-config
```

```bash
scripts/package-macos.sh
```

This makes an app and a disk image for the processor of that Mac. Both are signed only for this computer. To give them to others, sign and notarise them with your own Apple account.

## FFmpeg

`scripts/build-ffmpeg.sh` downloads fixed versions of FFmpeg, x264, dav1d, libvpx, Opus and LAME, checks them, and builds only the parts that the editor uses. The result is linked into the program, so nothing has to be installed next to it. It is built without `--enable-nonfree`.

## Small programs

Release builds are made for size where speed does not matter, and for speed in the parts that handle pictures and sound. See `[profile.release]` in `Cargo.toml`.
