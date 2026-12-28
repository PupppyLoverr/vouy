# Building and developing

Everything happens inside `apps/aevora`. It is its own Cargo workspace, so it never changes how Vouy builds.

## What you need

| Tool | Version | Why |
| --- | --- | --- |
| Rust | 1.95 or newer | Everything but the geometry library |
| Zig | 0.17 or newer | `crates/geometry/zig`. The build calls `zig` from the path, or the program that `ZIG` names. |
| Node | 20 or newer | Only to change the set of icons, to list the licenses and to make a package |

On Debian and Ubuntu the window needs these to build and run:

```sh
sudo apt install build-essential pkg-config libgl1 libegl1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon0 libxkbcommon-x11-0
```

## Commands

```sh
cargo run -p desktop                # the app, with your own workspace
cargo test --workspace              # all tests, no window needed
cargo clippy --workspace --all-targets
cargo fmt --all
cargo build --release -p desktop    # target/release/aevora
```

The first build takes a few minutes, because libraries are optimized in development builds too. Drawing would be slow without that. Later builds take seconds.

## Try things without touching your files

```sh
AEVORA_WORKSPACE=/tmp/try/files AEVORA_CONFIG_DIR=/tmp/try/config cargo run -p desktop
```

`AEVORA_TZ=America/New_York` runs the app as if the computer were in that time zone.

## Where things are

| Folder | What it holds |
| --- | --- |
| `crates/geometry` | Boxes on a canvas: a Zig library and the Rust code that calls it |
| `crates/core` | The model: files, pages, tasks, calendar, canvas, search, import and export. Knows nothing about windows. |
| `crates/bridge` | What agents can call, who may call it, and the MCP server |
| `crates/desktop` | The window. The program is called `aevora`. |
| `packaging` | Icons and a package script for each system |
| `scripts` | Icon table and end-to-end checks |

## Rename the app

The name is in one place, `crates/core/src/brand.rs`: the name people see, the short name for folders and files, the id for the desktop, and the start of the names of variables. The program name is in `crates/desktop/Cargo.toml`, and `packaging` and `scripts` use the same names. Existing workspaces keep working when the short name stays.

## Conventions

- Files stay small and do one thing. Comments say why, and there are few.
- Text for people is short, plain and in sentence case.
- A change goes through `Workspace` or `Board`, never straight to a file. That is what makes undo, saving and backups work.
- No `unwrap` on anything that came from a file, a person or another program.
