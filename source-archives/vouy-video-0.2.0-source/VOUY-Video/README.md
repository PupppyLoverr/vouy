# V-O-U-Y VIDEO

A video editor for the desktop. It runs on Linux. The Windows version was tried under Wine, not on a real Windows computer yet. The macOS version is prepared, but nobody has built it on a Mac. It is free, open source and works on your own computer, without an account. People edit by hand. AI agents can use the same tools in the same timeline, through a built-in MCP server.

![The window with a film open](docs/images/edit.jpg)

This folder stands on its own. It does not change the Vouy app in the rest of the repository.

## What it does

- **Editing**: any number of tracks, frame-exact trims (ripple, roll, slip, slide), snapping, nesting, multicam, speed curves, optical flow, proxies, unlimited undo that survives a restart, recovery after a crash.
- **Motion and effects**: keyframes with curves, expressions, masks, tracking, chroma key, cameras in 3D, particles, titles, a node graph.
- **Colour**: wheels, curves, a colour qualifier, LUTs, looks, shot matching, scopes, HDR.
- **Sound**: a mixer with effects and automation, loudness targets, noise and room echo removal, ducking, a sound library and a generator for music and effects.
- **Smart edits that stay editable**: rough cuts, silence and filler removal, captions, reframing, cutting to the beat, colour match, a complete film from one sentence, planned in stages that you can stop and change. They run on your computer. Every one can be changed and taken back.
- **Agents**: 137 tools, live resources and prompts over MCP, by standard input and HTTP. The editor is also an MCP client and can use other servers and providers with your own keys, among them ElevenLabs, Fish Audio and Higgsfield.
- **Built-in AI**: bring the key of a model service, and it plans, cuts and checks the film in the window. You can take the film back at any time.

What is not finished is in [docs/roadmap.md](docs/roadmap.md).

## Install

There is no download page yet. `scripts/package-linux.sh` makes the Linux files:

| File | How to use it |
|---|---|
| `.AppImage`, one file under 50 MB | `chmod +x` it, then open it |
| `.deb` | `sudo apt install ./` and the name of the file |
| `.tar.xz` | Unpack it and open `vouy-video` |

They need Ubuntu 24.04 or a system of the same age or newer. `scripts/package-windows.sh` makes an installer and a portable zip for Windows. [docs/building.md](docs/building.md) says more, also about macOS. The files are not signed, so Windows and macOS warn before they open them.

To build and start the program without a package:

```bash
cd VOUY-Video
scripts/build-ffmpeg.sh
cargo build --release -p vv-desktop
target/release/vouy-video
```

## Use it from an agent

```bash
vouy-video connect claude-code
```

shows what it would change in the settings of Claude Code, and changes it after your yes. It does the same for Claude Desktop, Codex, Cursor, VS Code, Gemini CLI and Zed, and `vouy-video config` prints the lines for others. While the app is open, agents work in the open project and you see every edit. Without the app an agent works on a film of its own, and you are offered it when you open the app.

```bash
vouy-video run examples/scripts/first-film.json footage=$PWD/trip.mp4 out=$PWD/first-film
```

makes a first film from one sentence and saves it as a project that you can go on editing.

More in [docs/mcp.md](docs/mcp.md).

## Documents

| | |
|---|---|
| [User manual](docs/manual.md) | How to edit, step by step |
| [Shortcuts](docs/shortcuts.md) | All keys, also in the sets of three other editors |
| [Films](docs/films.md) | The demo films, how they were made, and their sources |
| [Agents and MCP](docs/mcp.md) | Connect agents, permissions, all [tools](docs/mcp-tools.md) |
| [Architecture](docs/architecture.md) | The parts and how they fit |
| [Building](docs/building.md) | Linux, Windows and macOS |
| [Tests](docs/testing.md) and [measurements](docs/benchmarks.md) | What is checked, and how fast it is |
| [Known limits](docs/roadmap.md) | What does not work yet |

## Licence

AGPL-3.0-or-later, like the rest of this repository. The parts by others are listed in [packaging/THIRD-PARTY.md](packaging/THIRD-PARTY.md). All sounds, music and graphics in the library are free for any use.
