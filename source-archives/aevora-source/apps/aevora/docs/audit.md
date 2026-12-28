# Repository audit

Done on 2026-12-24, before any Aevora code was written. Sources: this repository at commit `a935f91`, and [s1dashu/quiet-md](https://github.com/s1dashu/quiet-md) at commit `e1cab92` (read only).

## What this repository is

Vouy 0.1.40, a native agent app.

| Part | Where | Notes |
| --- | --- | --- |
| Engine and command line | `src/`, Zig 0.17.1 | Sessions, tools, permissions, MCP host, ACP server. No outside dependencies. |
| Desktop app | `app/`, Rust 2024 with GPUI | Links the engine as a static library (`app/build.rs`). |
| Theme and controls | `app/src/theme.rs`, `app/src/ui/` | Colors come from three seeds with contrast floors. |
| Boards | `app/src/studio/board.rs`, `app/src/studio/board_view.rs` | Boxes, ellipses, text, notes, arrows, pen. Saved as `.vouyboard.json`. |
| Styles and docs | `docs/ui-style.md`, `CONTRIBUTING.md` | Bun for JavaScript tools, almost no comments, plain sentences. |
| License | `LICENSE` | AGPL-3.0-or-later. |

There is no `QUIET.md` in the repository and no copy of Quiet. The directive's "Quiet" is the upstream app `s1dashu/quiet-md`, so that is what was studied.

## What can be reused and what cannot

| Thing | Decision | Why |
| --- | --- | --- |
| Vouy's layout, spacing, control sizes, motion | Followed, written again for another framework | Same family feeling. The GPUI code cannot be used outside GPUI. |
| Vouy's icons | Copied, 61 files | At the owner's wish Aevora has the same icons. Where Vouy has an icon for a thing, its file is used; the rest comes from the Hugeicons free package (MIT) that Vouy uses too. |
| Vouy's fonts | Geist and Geist Mono, taken from their own project | OFL 1.1. Two other fonts in the repository have no license file next to them. |
| Vouy's engine | Not linked | Aevora must work alone. The apps talk over MCP. |
| `.vouyboard.json` | Read and written | Version 1 is documented by code and small. |
| Quiet's code, icons, name | Not used | The code is MIT but built on GPUI. The Nucleo icons are commercial. |
| Quiet's ideas | Learned from | Revision checks before agent writes, one transaction per batch, errors that say what to do next. |

## What Quiet does and does not do

Quiet has a strong document editor, databases, an Excalidraw port and an agent command line. It has no calendar page, no task system beyond a checkbox, no projects and no mind map. These are the parts where Aevora is a different product.

## How another app can work with Vouy

Checked by running a debug build of the engine with a scripted model, no key and no network.

- Vouy starts MCP servers listed in `~/.vouy/mcp.json`. Its desktop app asks the engine to load that file for each chat.
- It speaks newline-delimited JSON over stdio, sends `server/discover` first, then `initialize`. It accepts protocol versions `2025-11-25`, `2025-06-18` and `2025-03-26` and refuses `2024-11-05`.
- It passes only `HOME`, `LOGNAME`, `PATH`, `SHELL`, `TERM` and `USER` to a server. Folders must be arguments.
- It ignores `readOnlyHint` and `destructiveHint`. Permission rules look at tool names only, so names must say what a tool does.
- It does not check arguments against the schema. The server must.
- Up to 10 tools and 8 KiB of definitions open in one step.

So Aevora is an MCP server that Vouy can start. That needs no change in Vouy and also works with other MCP clients.

## The name

"Aevora" is in use by others, some of them close: aevora.ai (a memory app for notes and links), a focus timer for macOS, a Windows desktop shell, a publisher of a notes app. This was a web and package search, not a trademark search. The name is a working title. It lives in `crates/core/src/brand.rs`, and [building](building.md#rename-the-app) lists what else to touch when it changes.
