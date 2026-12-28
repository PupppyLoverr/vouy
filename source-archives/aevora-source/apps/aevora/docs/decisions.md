# Decisions

Each one says what was chosen, why, and what it costs.

## The window is drawn with egui

GPUI was ruled out by the brief. Four others were measured or read closely on 2026-12-24. Scores are a judgement from evidence, out of 100.

| | egui 0.38 | Slint 1.19 | Iced 0.14 | Own renderer | Xilem 0.5 |
| --- | --- | --- | --- | --- | --- |
| Screen readers | AccessKit, on Linux too | AccessKit | None | To be built | AccessKit |
| Free drawing for a canvas | Yes | No drawing widget | Yes | Best | Yes |
| Tests without a window | `egui_kittest`, good | Internal crate | Yes | To be built | Yes |
| Right-to-left text | Broken | Works | Works | Works | Works |
| License | MIT or Apache-2.0 | GPL-3.0-only fits | MIT | Permissive | Apache-2.0 |
| Smallest app, stripped | 13.3 MB | 19.3 MB | 14.1 MB | Not built | Needs a newer Rust |
| Score | 79 | 71 | 60.5 | 50 | 69.5 |

egui won for the canvas, the tests and the accessibility tree. It costs two things:

- Arabic and Hebrew are drawn in the wrong order and cannot be edited well. What is stored stays correct. See [limitations](limitations.md).
- A release every two months breaks code. The version is pinned.

The renderer is `glow` (OpenGL). The `wgpu` one added 5.5 MB and did not start on a machine without a Vulkan driver.

## The model does not know about the window

`crates/core` has no drawing code. It can be tested in milliseconds, the MCP server uses it without a window, and another interface could replace this one.

## Zig does geometry over many boxes

One small library goes over all boxes of a canvas at once: which ones are in view, what a dragged one snaps to, and how linked ones push each other apart. The numbers and the rules are in [the Rust and Zig boundary](zig.md). Nothing else is written in Zig, because nothing else gained from it.

## Files, not a database

Notes and documents are Markdown files. Tasks, projects and events are one JSON file each. A canvas is a folder with a snapshot and a journal. People can read, back up, sync and search all of it with other tools. A database would make large lists faster to query, but everything fits in memory at the sizes a person reaches, which the measurements in [performance](performance.md) show.

## Agents come in through MCP

MCP is what Vouy already speaks. A private protocol would need changes in Vouy, and would serve only Vouy. The tools take typed operations instead of commands as text.

## Icons and fonts

Vouy's icons, with one stroke width, and Hugeicons free (MIT), the set most of them come from, for what Vouy has none of. Geist and Geist Mono (OFL 1.1) for text. Both are inside the program, so nothing depends on what is installed.
