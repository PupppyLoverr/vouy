# Architecture

vo.uy Design is a desktop program made of four layers. Each layer only knows the ones below it.

```
app                 the window: GPUI views, input, dialogs
crates/core         editing, files, tools, MCP, bridge to vo.uy. No window code
vendor/desigma/*    document model, layout, rendering, text, SVG, export, Figma files
crates/kernel, zig  small number crunching functions in Zig
```

The folder is its own Cargo workspace with its own lock file, version and target folder. Nothing in the vo.uy app depends on it, and it depends on nothing in the vo.uy app.

## Why this foundation

Three open source design apps were read and partly compiled before any code was written: FigCraft (commit `44e704b`), desigma (`f79d7cf`) and Rovar (`3b4cd01`). The vo.uy app itself was the fourth candidate.

| | FigCraft | desigma | Rovar | vo.uy SVG panel |
| --- | --- | --- | --- | --- |
| License | MIT or Apache-2.0 | MIT or Apache-2.0 | MIT | AGPL-3.0-or-later |
| User interface | egui, forked | egui | GPUI, forked | GPUI 0.3.0 |
| Rust code | about 663,000 lines | about 121,000 lines | about 128,000 lines | part of the app |
| Packages in the lock file | 908 | 832 | 928 | shared with the app |
| Git dependencies | many | none | 41 packages | none |
| Document model | Rich, UI-free crate, half of it for boards, motion and comments | Rich, UI-free crate, also carries boards and motion | Private modules, frames can not be nested | SVG text |
| Vector geometry | Very strong | Vector networks, booleans as polygons | One contour per path | SVG paths |
| Selection and transforms | In a 233,000 line engine | In the egui app | In the app | Basic |
| Text | Own shaping, strong | cosmic-text, caret geometry without a window | GPUI shaping | SVG text |
| Auto layout | Yes, with grid | Yes | Yes, taffy | No |
| Components | Yes | Yes, with variants | Yes, not nested | No |
| Undo | Snapshots | Commands that return their inverse | Snapshots | Text history |
| Files | Own format | One JSON file, no version | Container with versions | SVG |
| Import and export | SVG, PDF, Figma and more | SVG, PNG, JPEG, PDF, code | SVG, PNG | SVG, PNG |
| Rendering | CPU and GPU | tiny-skia tiles on the CPU, wgpu 29 | GPUI fork | GPUI |
| Tests | 663 of 664 passed in the five crates that were tried | Large suite, runs here | 11 of 11 in two small crates | In the app |
| Tools for agents | MCP | MCP | Own socket protocol | MCP helper |
| Taking parts out | Five crates come out alone, rendering and SVG need about 30 git packages | Six crates come out alone | Only small crates | Tied to the panel |

The six crates of desigma that have no user interface became the base:

- They come out whole: document, layout, rendering, text, SVG and export fit together and have no git dependencies.
- Commands return their inverse, which makes undo exact and cheap.
- The renderer fills square tiles in memory. GPUI can show those as images, so the canvas and an exported PNG come from the same code.
- It uses the same cosmic-text version as GPUI 0.3.0.

FigCraft has the stronger geometry, but its renderer needs a set of git packages of one author, and its engine is one object of 233,000 lines. Rovar is closest on the surface because it uses GPUI. It is built on a fork of GPUI though, has no library to depend on, and can not nest frames. The SVG panel of vo.uy edits SVG source and stays what it is: a quick editor inside a task.

The user interface of desigma was not taken. The window here is new, on the GPUI version and the design system of vo.uy.

The reader for Figma files (`fig`) came later from the same place. `crates/core/src/figma.rs` turns what it reads into a document that passes the file check, on a thread with a large stack. Limits hold back files that unpack or multiply to more than the app can hold, and what is lost on the way is told in plain sentences.

What was changed in the copies is listed in `vendor/desigma/UPSTREAM.md`.

## Rust and Zig

Rust holds everything with state: the document, editing, files, tools and the window.

Zig holds five jobs that are plain loops over numbers:

| Function | Used for |
| --- | --- |
| `vdk_index_build`, `vdk_index_query` | A packed R-tree over layer boxes, for hit tests and marquee selection |
| `vdk_snap` | Alignment and equal spacing while a layer is moved, resized or drawn |
| `vdk_simplify` | Fewer points for a pencil stroke before curves are fitted |
| `vdk_swap_red_blue` | RGBA tiles to the BGRA order that GPUI wants |
| `vdk_field_build`, `vdk_lens` | The distance field of a shape, and the bent backdrop, light, tint and legibility of the glass effect |

The rules for the boundary: functions are pure, take pointers with lengths, write only into buffers of the caller, never allocate and never keep a pointer. `crates/kernel` is the only place with `unsafe` calls to it. It checks lengths, and a unit test compares `vdk_abi_version`. `crates/kernel/build.rs` builds the library with `zig build` for the baseline CPU of the target.

## The document

`vds_doc::Document` is a map of nodes with an ordered list of pages. A node has an id that never changes, a parent, ordered children, a transform relative to its parent, a size, paints, a stroke, effects and a kind: page, frame, group, rectangle, ellipse, line, polygon, star, vector, text, boolean, component or instance. A picture is a paint that refers to its bytes by SHA-256.

The model can hold more kinds than the app offers, because desigma also has boards. The file check accepts them, the renderer draws them, and the app shows them as layers.

`Editor` in `crates/core/src/editor.rs` owns a document, the undo history, the current page and the selection. What only belongs to the window, such as zoom, hover, open menus and folded layers, stays in `app`.

Every change goes through a method of `Editor`:

1. The input is checked. Wrong input returns an error and changes nothing.
2. The change runs in a transaction. Layout runs again around the layers it touched.
3. The transaction becomes one undo step, or nothing if nothing changed.

A drag changes the document live and becomes one step at the end. Escape brings back the exact document.

## Drawing

`TileCache` from `vds-render` draws the visible part of the page into tiles of 256 by 256 pixels. It compares the document with what it drew before and redraws only the tiles that a change touches. Worker threads, one for each core from 2 to 8, draw the tiles. After a zoom it shows the old tiles scaled until the sharp ones are ready, a few per frame.

A tile remembers how long it took. When the changed tiles in view would take far longer than a frame, for example under a large glass, all of them are drawn at once with a half or a quarter of the pixels in each direction. Drafts with a quarter are drawn in blocks of up to 2 by 2 tiles, so that the room around a tile for blurs and glass is drawn once. A moment after the last change they are drawn in full. Measured in the release build on 4 virtual cores without a graphics card, drawing tiles after a move, middle of 40 moves over a photo. The table is from 0.3.0, before the new glass lens:

| | 1280 x 880 | 2560 x 1760 |
| --- | --- | --- |
| Layer of 400 x 300 | 3 ms | 11 ms |
| Glass of 400 x 300 | 15 ms | 16 ms |
| Glass of 1200 x 800 | 17 ms | 25 ms |

Without this step the last one took 520 ms for all tiles. `crates/core/tests/speed.rs` measures it. The numbers leave out what GPUI needs to show the tiles.

With the lens of 0.4.0, a large glass on a 2x screen takes about 35 to 39 ms for a frame while it moves, and 1.3 to 1.6 s until it is sharp. The lens never folds: the places it reads stay in order, which tests in `zig/src/lens.zig` and `crates/kernel/src/glass.rs` check.

`app/src/canvas/tiles.rs` swaps the colour order, wraps each tile in a GPUI image and frees images that are no longer used. Handles, outlines, guides and the text caret are drawn on top by GPUI.

## Speed and memory

Tiles: the renderer draws a tile and hands its pixels to the canvas once (TileCache::hand_over). The canvas keeps the picture for as long as the cache contains its key, and frees it with the next frame. follow_view bounds the cache by the view, a ring around it and one more view.

Changes: Editor::touched_since names the layers whose properties changed since a revision, or nothing when more than that changed. The canvas passes them to TileCache::hint, which compares only these layers and rebuilds only their part of the spatial index. Debug builds compare the result with a full one.

Edits: a transaction works on the document itself and takes everything back when it fails. Updating instances also works on the layers themselves and undoes its work, in place of a copy.

Layers: the document keeps each layer behind a shared pointer (`Nodes` in vendor/desigma/doc/src/nodes.rs). A copy of a document and the snapshot of the renderer hold the same layers, and a layer is copied when it is changed while somebody else holds it. Parts that most layers leave empty, such as animation, interactions and variables, take one pointer (`Rare`), and small maps are sorted lists (`Few`). The file format is the same. crates/core/tests/memory.rs fails when a layer takes more than its limit.

Graphics driver: vendor/gpui_renderer_wgpu starts OpenGL on Linux only when Vulkan finds no graphics card that can show the window. UPSTREAM.md there lists the changes.

Memory: vendor/desigma/render/src/cache.rs holds decoded pictures for all threads, up to 128 MB, the oldest go first. app/src/memory.rs sets limits of the allocator at start and frees tiles, pictures, shadows, glass shapes, laid out text and free memory at rest. It is called from the watch loop of the document, so it needs no thread of its own. A window that is not in use rests after one second.

Files: from 4 MB on, `file.rs` reads the two passes over a file on two threads. A design with more than 5,000 layers or 8 MB of pictures is written in the background (`app/src/documents.rs`).

Gate: `packaging/gate.sh [COMMIT]` measures an earlier commit and this code with `crates/core/tests/gate.rs` and fails when reading, writing, drawing, glass or drawing memory got more than a tenth worse. `packaging/measure.sh` fails when `MAX_PSS_KB` is set and the start memory is larger.

## The window

| Folder in `app/src` | What it holds |
| --- | --- |
| `ai` | The AI bar, its pickers, the chat and the cursors of agents |
| `canvas` | The page: input, the view and its flights, marks, tiles, links between frames (`links.rs`), presenting (`present.rs`) |
| `panels/left` | Layers, assets, variables, find and comments, one file each |
| `panels/right` | Design with one file per section, Prototype and Inspect |
| `shell` | Header, tool dock, bar above the selection, start screen |
| `overlays` | Menus, color picker, dialogs, command palette, messages |
| `ui` | The kit: buttons, fields, slider, angle dial, rows, popovers |

The canvas is painted over the whole window. `shell::frame` lays the header and panel surface on it with a rounded opening, and only the dock and the bar above the selection float over the canvas. The state is one `Workspace`. The canvas and the two panels are thin views of their own, and the panels are cached: panning, zooming and moving the pointer draw the canvas again and reuse the panels.

A command is one entry of `Cmd` in `commands.rs`. Keys, menus, the command palette and the list of shortcuts all read that table.

Keys can be changed: `app/src/keymap.rs` records them, and the bindings are built from the table, a preset of Figma keys and the keys chosen by hand.

`app/src/canvas/box_marks.rs` has the handles for gradients, shadows, padding and gap, and `ops/on_canvas.rs` their changes. The search field of the Design tab hides the sections that do not fit the typed words. Named gradients and grain are made of ordinary paints and effects (`ops/looks.rs`). Offset paths, corners, width profiles, image trace and text on a path are in `ops/shapes.rs`. A grid is an auto layout with a number of columns, in the engine and as CSS grid on websites.

Controls come from `ui`. `Tips` gives a button its tooltip and the same name for screen readers. A test walks through the panels and fails when a control has no name.

Pictures of components and recent files are drawn on other threads. Those of files are kept in the `thumbnails` folder of the data folder.

Hit tests use the R-tree for candidates and then the real outline, so a click in the empty corner of a circle goes through it. Clipping frames, hidden and locked layers count.

app/src/ui/fold.rs holds what the panels keep folded or open, as one global that is read from the settings at the start and written back on each change. It also draws the ring around the field that has the keyboard. app/src/panels/right/design/add.rs draws the row that adds what a layer does not have. app/src/shell/templates.rs is the place for templates: a row on the start screen and a page with all of them. app/src/shell/sky.rs draws the sky there as one still picture with letters over it; the letters change three times a second, and only while the window is in front and motion is not reduced. The settings file has two new optional lists, folded and detailed, with limits on their length. app/src/tests/ui_look.rs tests the frame and writes pictures of it when VOUY_DESIGN_SHOTS names a folder; VOUY_DESIGN_ONLY limits them to names that start with one of the given words.

## Prototypes

Links between frames are properties of layers in the document. `crates/core/src/ops/prototype.rs` changes and checks them. After every edit, links to layers that are gone are removed in the same undo step. `crates/core/src/canvas/links.rs` has the shape of the arrows on the canvas.

`crates/core/src/play.rs` plays them. `Player` works on a copy of the document, takes pointer, wheel and key events and the time, and gives a small document with one page that the renderer draws like any other. It has no clock of its own, so the same events always give the same pictures. The app gives it the time of the window in `app/src/canvas/present.rs`, draws only while something moves, and asks before a link opens.

`crates/core/src/play/html.rs` writes one web page. What does not move by itself is one picture. Frames that scroll, layers that stay in place and copies that change their variant are parts of their own. Smart animate between frames is a row of pictures made with the player. Names and links are data in the page, and its content security policy forbids the network and any script but its own.

`play/input.rs` handles what is more than a click: views, scrolling, pointer position, value changes, gestures, dragging with snap points, form fields and focus. `ops/variants.rs` makes the states of a control. `play/serve.rs` serves the web page of a prototype to a phone: it listens on the local network address only while the preview is on, and answers only the path with 128 random bits.

## Animations

The document stores the resting design, and tracks and clips lie next to it on each layer. `crates/core/src/ops/motion.rs` has the checked edits of keyframes, clips and the timeline. `ops/pose.rs` puts the evaluated layers of one moment in the place of the stored ones only while something is painted or looked up (`show_at`, `put_back`). An edit with a pose set starts from what is shown and is turned into keyframes, or into the same change of the design, so evaluated values are never stored. `ops/film.rs` draws an animation as pictures, a strip or an SVG, and `ops/motion_css.rs` writes CSS keyframes. `play.rs` remembers when each shown frame came and evaluates its timeline from there. `tools/motion.rs` is the tool design_motion. In the app, `app/src/motion` has the state and playing (`mod.rs`), the timeline (`timeline.rs`), the right panel (`panel.rs`, `presets.rs`, `ease.rs`), the path on the canvas (`path.rs`) and the export (`save.rs`). The canvas moves the clock on when it paints, so the side panels are not built again for each frame.

## Websites

Websites are made in crates/core/src/site. plan.rs says which frames are pages and what is missing, edit.rs has the validated methods of Editor and the checks for files, blocks.rs draws sections, flow.rs finds rows and columns in frames without auto layout, build.rs turns layers into elements and classes, style.rs collects the CSS, html.rs writes and escapes the markup, fonts.rs packs fonts as WOFF, and files.rs puts the site together and writes it without following links or replacing files unasked. The settings live in the document (vendor/desigma/doc/src/site.rs) as SiteSettings and, for each layer, SiteProps; links to pages, layers and web addresses are the interactions of the prototype. app/src/site holds the panel (panel.rs), its lists (menus.rs) and the background work of export and preview (make.rs). tools/site.rs is the MCP side. modes.rs draws the starting pages of the kinds of site and translations, report.rs the weights and problems of pages, subset.rs empties the unused outlines of TrueType fonts, and site.js with extras.css run search, filters, pages of a list and larger pictures in the browser of the visitor. app/src/site/publish.rs writes the files into a Git checkout, commits only them and pushes, with hooks turned off.

## Markup, review and blocks

crates/core/src/markup reads and prints markup: parse.rs makes elements with line numbers, sugar.rs turns ready parts such as button, input and grid into plain layers, attrs.rs and values.rs know every attribute in both directions, icons.rs and icons.txt hold the icons, and print.rs writes layers as markup. crates/core/src/ops/markup.rs applies it to the document through Editor::write_markup, as one undo step: it compares with what is there, writes only differences, and repeats the layout until it is stable. crates/core/src/review.rs looks at a page and returns findings with ids and a fix; Editor::fix_findings applies them as one step. crates/core/src/blocks holds small markup files that are built into the program, and theme.txt with the shared variables. crates/core/src/tools/write.rs has the five tools, guide.txt the guide. ops/design_system.rs makes variables and styles from what layers use, applies them and draws variations. vendor/desigma/export/src/kit.rs writes code with components and SwiftUI. In the app, panels/left/blocks.rs and panels/left/review.rs draw the lists and shell/templates.rs the row on the start screen. The pictures of blocks are drawn on a background thread, once for each window, when they are first shown.

## Copies, data, colors, arrows and versions

The app side of these features is in app/src/extra, one file for each, with the commands in extra/mod.rs (ExtraCmd). Changes to documents are methods on Editor in crates/core/src/ops: repeat.rs, data.rs, colors.rs, cutout.rs, arrows.rs and sections.rs. A repeat grid is a frame with wrapping auto layout, and an arrow is a connector of the engine, so neither needs a new kind in the file. Arrows are routed again in the engine (vendor/desigma/engine/src/connect.rs) at every preview and commit. crates/core/src/versions.rs keeps versions of saved files in the versions folder of the app data folder, by the path of the file, with limits on number and size. The color vision filter works on the drawn tiles and never on the document. Agent tools for all this are in crates/core/src/tools/repeat.rs, colors.rs and arrows.rs. app/src/panels/right/relative.rs reads numbers that begin with a sign.

## Screenshots as designs

`crates/core/src/replicate` reads a picture: `pixels.rs` finds areas of one color or gradient, `measure.rs` their boxes, corners, borders and parents, `shadow.rs` shadows, `trace.rs` small marks as vectors, `layout.rs` auto layouts, `words.rs` lines of text with size, weight and color, and `draft.rs` writes the layers. It finds where text is but does not read it: the agent, who sees the picture, gives the words. `crates/core/src/replicate_match` compares a frame with the picture: `score.rs` counts equal and nearly equal pixels and names the regions that differ most, `fit.rs` tries fonts, weights, sizes and spacing for one text, and `nudge.rs` moves a layer to where it fits best. A fit that makes the picture worse is not applied. The tools are `tools/replicate.rs` and `tools/compare.rs`. `ops/original.rs` keeps the original in the frame as a hidden, locked layer that exports leave out, and `app/src/extra/recreate.rs` lays it over the design.

## Proposals, compare and merge

`crates/core/src/proposals.rs` keeps changes that an agent proposes next to a file, and `adopt.rs` brings them into a document that changed since. `showing.rs` tells tools which page and layers the open window shows. `crates/core/src/merge` compares two designs and merges three by layer id and property, and `merge/cli.rs` has the commands for Git. What cannot be decided is a question, never a silent choice. The windows are `app/src/extra/proposal.rs` and `compare.rs`.

## Web pages, Figma and tokens in

`crates/core/src/html_import` reads HTML and CSS without a browser: `dom.rs` and `css.rs` read, `style.rs` works out the style of each element, `tailwind.rs` knows Tailwind classes and `build.rs` makes layers. It runs no script and reads only files in the folder of the page. `app/src/figma` reads what Figma puts on the clipboard, and `folder.rs` imports a folder. `crates/core/src/tokens` reads and writes design tokens.

`crates/core/src/video.rs` gives the frames of an animation to an ffmpeg that is installed. The app does not bring one. `site/collections.rs`, `prose.rs`, `feed.rs` and `forms.rs` add entries, Markdown, a feed and forms to websites. `vendor/desigma/export/src/pdf` writes PDF with vectors and parts of fonts.

## The message box

`app/src/ai/bar.rs` has one box for messages to agents, `message_box`. It stands alone over the canvas, in one card with the chat, in the Chat tab of the right panel, and on the start screen. The text, the chat and the agents belong to the window and not to the place of the box, so moving it changes nothing else. `app/src/ai/chat.rs` draws the rows of the chat for both places. The headline of the start screen is an outline, so its typefaces are not in the program.

## Plugins

`crates/core/src/plugins/script.rs` is a small interpreter for `.vouyplugin` files. It has no function for the network or for programs. It changes the design through the same operations as the tools (`ops/plugins.rs`). A run is one undo step or nothing, with limits on time, steps and memory. `store.rs` keeps the plugins and what each was allowed to read or change. A script that changed loses that permission. See `docs/PLUGINS.md`.

## Editing together

`crates/core/src/live` shares one design on a local network. The host holds the design and puts the changes of guests together with its own, with the merge of `crates/core/src/merge`. Messages are encrypted with keys made from X25519 and the invite code (the `ring` library). `app/src/extra/live.rs` is the window side. See `docs/LIVE.md`.

## Files

A `.vouydesign` file is one JSON object:

```json
{"type": "vouydesign", "version": 2, "app": "0.6.1", "document": {}, "images": {"<sha256>": "<base64>"}}
```

- Version 2 added triggers, drag rules, form fields and scroll-linked timelines. Version 1 files open unchanged.
- A file with a newer `version` is refused with a message that says so. It is never opened halfway.
- Opening checks the tree, the links, the numbers and the pictures. Broken files are refused with the reason.
- Saving writes a new file next to the old one, syncs it and renames it over. The app remembers what the file looked like. When another program changed it, saving stops and asks. A window without changes of its own takes the new version as one undo step.
- A copy of unsaved work goes to the data folder every few seconds. After a crash the app offers it.

| | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Data | `~/.local/share/vouy-design` | `~/Library/Application Support/vo.uy Design` | `%APPDATA%\vo.uy Design` |
| Settings | `~/.config/vouy-design` | the same folder | the same folder |

`VOUY_DESIGN_HOME` puts both in one folder of your choice.

## Tools and vo.uy

`vouy-design mcp` is an MCP server on standard input and output. It calls the same `Editor` methods as the window. See `docs/TOOLS.md`.

vo.uy and vo.uy Design find each other through one small file and talk through one command line. See `docs/INTEGRATION.md`.

## Agents in the app

`crates/agents` starts agents and knows nothing about windows. `vendor/zeron` speaks with each program. For a request, `run.rs` starts the agent in an empty folder with one MCP server: this program as `vouy-design agent-link`, which passes the calls on to the app over a port on this computer, with a key for each agent. `desk.rs` runs the tools on a copy of the open document and hands the result to the window as a note.

The window merges it with `adopt::merge`, as proposals do: the state the tool began with, the document now and the result. So changes of the person stay, and all changes of a request join one undo step (`Editor::take_help`). `team.rs` starts helpers, gives each its frames and refuses changes to those of others. `chats.rs` keeps the chats.

Nothing of this runs before the bar is opened: no thread, no port, no program.

## Security

- An agent reaches designs in one folder through the design tools. Claude Code, Codex, OpenCode, Pi and Grok have their own tools taken away. For other agents that is not possible, so the person has to allow them first. See `docs/AI.md`.
- The app installs an agent only after it has shown the command. It never reads the keys of an agent.

- The app runs no background service. It uses the network only when you start the phone preview, editing together or publishing a site, install an agent or look at the registry of agents. The first two open a port on the local network until they are stopped. While agents work, a port is open to programs on this computer only.
- Other programs it starts are agents, ffmpeg, for a video export, and Git, to publish a site after a question. A website is only written into a folder that was picked, and its preview is opened in the browser from a local folder.
- Editing together has had no outside review. Anyone who has the invite code while sharing is on can see and change the design.
- A plugin cannot use the network or start programs, and reaches files only in a folder that was allowed.
- A request from another program can only name a file to open, a project and a task. There is no link scheme, and no request can run a command, save or export.
- Tools reach only the folders they were started with. Links that lead out are refused.
- Exports into a project can not leave it.
- Imported SVG files can not load other files or addresses.
- Sizes are limited: documents, pictures, SVG files and exported pixels.
- The app does not read the settings or keys of vo.uy.

## Limits

- The agents were tried with a stand-in for them, and five of the real programs with a stand-in for their provider. None was tried with a real account.
- Booleans and flattened shapes turn curves into short lines.
- In a PDF, effects such as blur, glass and textures are pictures. The rest are vectors.
- A screenshot becomes a design that looks nearly the same, not the same file. Smoothing of letters differs between programs. Photos and icons in it stay pictures, and the font must be installed.
- Layers copied in Figma were tested with files made for the tests, not with a real clipboard from Figma.
- Video needs an installed ffmpeg and has no sound. MP4 with libx264 and WebM with libvpx-vp9 were tried, on Linux.
- Web pages that need scripts to build themselves open empty or in part.
- SVG import keeps shapes, text, gradients, clips and simple effects. Patterns, filters it does not know and scripts are left out.
- Changing one property of a layer in an instance keeps that property only. A random test edits components, instances, variants and properties and then checks that a harmless change of a main component changes nothing else. It ran clean for 3,000 seeds.
- A library is another design file that was picked by hand. Its version is the time the file was saved. Copies in a document work without the file, but updates need it.
- Combining components as variants puts them in a row.
- Changes can be given back to a main component of the same document, not to one of a library.
- Fonts with optical sizes look slightly different from the same text in an SVG viewer.
- Prototypes do not play video and take no game controller. In the web page of a prototype, only position, scale, rotation and opacity of timelines play, smart animate between variants and overlays is a dissolve, variables do nothing, and glass on a frame that scrolls or changes does not show what is behind it.
- An SVG with thousands of CSS rules and elements takes some seconds to import, and the window waits for it.
- A layer draws at most 32 effects, the first visible ones. Many layers with very wide shadows can still be slow.
- While a layer is dragged or a text is typed, no recovery copy is written. The next one follows when that ends.
- The canvas is drawn by the CPU, not by the graphics card. No speed was measured against other apps. A large glass on a large screen is less sharp while it moves.
- Linux is the only system where the app was run so far. The Windows program is built on Linux and was tried under Wine, not on real Windows. The files for macOS packages, and those for building on Windows, exist and were not tried.
- Variable font axes cannot be set, and a layer cannot have several strokes with effects of their own.
- The store front has no cart or checkout of its own. It links to a payment page.
- Text on a path turns the letters into shapes.
- Exported websites were looked at in Chromium only. Effects on scroll need a browser with CSS scroll timelines and are left out in others. A page made only for phones is stretched on a wide screen.
- CSS and SVG leave out animated properties they cannot express. Texts, vector points and picture crops cannot be animated.
- Copies in a repeat grid are plain layers. Data is read once, not linked to its file.
- Earlier versions belong to the path of a file, so a file that was moved starts with an empty list.
- The text of the app is in English only.
