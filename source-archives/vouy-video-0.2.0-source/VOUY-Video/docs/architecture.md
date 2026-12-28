# Architecture

V-O-U-Y VIDEO is one Rust workspace. The desktop app, the command line and the MCP server are three doors into the same editing session, so everything a person can do by hand an agent can do too, and both use the same undo history.

## Why Rust and GPUI, and not Rattle

The brief asked for "Anthropic's Ruttle". The project is called [Rattle](https://github.com/anthropics/rattle). It was cloned, read and ruled out on 23 December 2026:

- Its README calls it a research preview that is "not maintained and not accepting contributions", and asks people not to use it "for production use cases".
- It targets x86-64 Linux only and has no window, GPU, audio or video libraries. An editor for Windows and macOS cannot be built on it.
- Its bootstrap is stated at 4 to 6 hours on 12 cores and 32 GiB of memory.

The brief named Rust with GPUI as the replacement. GPUI 0.3 draws with the GPU on Linux, macOS and Windows, has no web view, keeps the app small, and is what the Vouy app in this repository already uses. C is used in one place: a thin layer over FFmpeg. Zig was considered for that layer and left out, because it would add a second toolchain for about 1,500 lines.

## The parts

```
        people                    agents                     scripts
          |                          |                          |
     vv-desktop                   vv-mcp                      vv-cli
     (GPUI app)            (stdio and HTTP server)        (command line)
          |                          |                          |
          +------------- vv-tools: one App, all tools ----------+
                             |                 |
                         vv-engine         vv-connect
                 (session, playback, jobs,  (other MCP servers, providers,
                    export, autosave)        keys, permissions, activity)
                             |
      +----------+-----------+----------+-----------+---------------+
      |          |           |          |           |               |
   vv-render  vv-media   vv-audio     vv-ai     vv-library   vv-interchange
   pictures,  FFmpeg     mixing,    detection,  sounds, looks, EDL, FCPXML,
   effects,   decode,    effects,   planning,   titles,        XML, OTIO,
   text,      encode     synthesis  assistant   templates      captions
   motion
      |          |           |          |           |               |
      +----------+-----------+----------+-----------+---------------+
                             |
                     vv-core and vv-frame
            (project model, commands, undo, parameter
               definitions, expressions, colour)
```

| Crate | What it holds |
| --- | --- |
| `vv-core` | The project model, every edit as a `Command`, undo and redo, saving, autosave and recovery, the definitions of all effects, transitions, generators and parameters, keyframes, expressions |
| `vv-frame` | The picture type and colour conversion |
| `vv-media` | Reading and writing media through FFmpeg: seeking, export presets, encoders, hardware encoding where the machine has it |
| `vv-render` | The compositor: layers, blend modes, masks, 2D and 3D motion, effects, transitions, text, particles, node graphs, scopes, tracking, optical flow, LUTs |
| `vv-audio` | The mixer, audio effects, loudness, beat detection, the synthesiser for music and sounds |
| `vv-ai` | What the app can find in media (shots, speech, faces, motion, colour), search, and the planners that turn a wish into edits |
| `vv-library` | Sounds, music, looks, titles, motion presets and templates that ship with the app, each with its author and licence. Also the arrangements for several pictures (`arrange.rs`) and the recipes for kinds of film (`recipes.rs`, one file each in `data/recipes`) |
| `vv-interchange` | Timelines from and for other editors, caption files |
| `vv-engine` | The session: the open project, caches, playback, background jobs, the export queue, the kept parts of exports, the list of recorded yeses |
| `vv-connect` | The MCP client, providers for generated media, encrypted keys, permissions, the activity log |
| `vv-mcp` | The Model Context Protocol server, independent of video |
| `vv-tools` | The tools agents use. Also what the assistant in the app uses |
| `vv-cli` | Commands for scripts, and the MCP server without a window |
| `vv-desk-*` | The window, cut into crates that build apart. See [The window](#the-window) |
| `vv-desktop` | The program: `main.rs`, the demo project and the one list of the regions of the window |

## The window

The window is cut into crates, so that a change in one region builds in seconds and a region that does not compile stops nobody else.

| Crate | What it holds | In 0.1.0, under `vv-desktop/src/` |
| --- | --- | --- |
| `vv-desk-base` | What all share: theme, assets, the controls in `ui/`, state, settings on disk, commands, keys, edits, files, the registry and the asks | the same file names, and `panels.rs` (now `registry.rs`) |
| `vv-desk-frame` | The window itself with its top bar | `shell.rs` |
| `vv-desk-timeline` | The timeline | `panels/timeline/` |
| `vv-desk-picture` | The picture and its time row | `panels/monitor.rs` |
| `vv-desk-bottom` | The bottom line and the field that finds commands | `palette.rs` |
| `vv-desk-strip` | The strip under the picture and the whole film | new |
| `vv-desk-lists` | Footage, the library, effects to choose from | `panels/browser.rs`, `panels/library/`, `panels/effects/` |
| `vv-desk-words` | Captions and spoken words | `panels/captions/` |
| `vv-desk-details` | The settings of what is selected | `panels/inspector/` |
| `vv-desk-effects` | Effects as a graph | `panels/nodes/` |
| `vv-desk-masks` | Masks and tracking | new |
| `vv-desk-colour` | Colour, looks, scopes | `panels/colour/`, `panels/looks/`, `panels/scopes/` |
| `vv-desk-sound` | Sound and the mixer | `panels/sound/`, `panels/mixer/` |
| `vv-desk-motion` | Keyframes and layers | `panels/keyframes/`, `panels/layers/` |
| `vv-desk-cameras` | Several cameras | new |
| `vv-desk-export` | Export and its queue | `panels/export/`, `panels/queue/` |
| `vv-desk-settings` | The settings window | `settings.rs` |
| `vv-desk-start` | The start page, new projects, templates, samples | `dashboard.rs`, `new_project.rs`, `templates.rs`, `samples.rs` |
| `vv-desk-ai` | The assistant and the connections | `panels/assistant/`, `panels/connections/` |
| `vv-desktop` | The program, and the tests that need every region | `lib.rs`, `main.rs`, `demo.rs` |

The rules:

- A region depends on `vv-desk-base` and on the crates below the window. It never depends on another region or on the frame. The frame depends on the base only. `cargo tree -p vv-desk-frame` shows it.
- Every crate of the window starts with `pub use vv_desk_base::*;`, so `crate::theme::Theme` or `crate::ui::button` reads the same in all of them.
- Every region has one `pub fn register(r: &mut Registry)`. `crates/vv-desktop/src/lib.rs` calls them all, and nothing else knows every region.
- Only what more than one region needs belongs in the base, because a change there builds everything again.

The seams, all in `vv-desk-base`:

- `registry` is how a region gets into the window. Today's window uses `panel`, `command`, `settings_page` and `start_page`. The new window has `list` (a list of the left side), `tool` (a view in the place of the timeline, with its head and its face of the right side), `side_face` (the right side by what is selected), `top_centre`, `bottom_line`, `strip`, `strip_marks`, `whole_film` and `time_switch`. `r.part("name", register)` names a part: panels, commands and pages are listed by these names, so the order of the regions never shows.
- `asks` is what one region asks of another, such as `asks::timeline::zoom(cx, 1.6)`. The region that owns a group answers once in its `register`, with `asks::timeline::answer(Answers { .. })`. In a program without that region nothing happens, and a question gets an empty answer. The groups are `timeline`, `monitor`, `browser`, `palette`, `settings`, `inspector`, `assistant`, `colour`, `keyframes`, `new_project` and `dashboard`, and `asks.rs` lists every question. A new question is one line there and one field in the owner's `Answers`.
- `state` holds the open project, the selection and the playhead for all regions.
- Pieces that two regions need were moved into the base: `rows`, `stage`, `draw`, `names`, `script`, `placing`, `kit`, `presets`, `stills` and `window`.

The names of the registry. A region calls the first column in its `register`. The last column reads it: the frame does, and for the pages of the settings the settings window.

| A region calls | With | Read with |
| --- | --- | --- |
| `r.panel` | `PanelDef` | `registry::view`, `def`, `name`, `placed`; `exists` is true only for a panel of this build |
| `r.command` | `CommandDef`, made by `commands::command` | the global `Commands` |
| `r.settings_page` | `SettingsPage` | `registry::settings_pages` |
| `r.start_page` | a `Make` | `registry::start_page` |
| `r.list` | `ListDef` | `registry::lists` |
| `r.tool` | `ToolDef`, whose `head` gives a `ToolHead` | `registry::tools`, `registry::tool` |
| `r.side_face` | `SideFace` for one kind of `Selected` | `registry::side_face` |
| `r.top_centre`, `r.bottom_line`, `r.strip` | a `Make` | `registry::top_centre`, `bottom_line`, `strip` |
| `r.strip_marks` | a function that gives `StripMark`s | `registry::strip_marks` |
| `r.whole_film` | `WholeFilm` | `registry::whole_film` |
| `r.time_switch` | `TimeSwitch` | `registry::time_switches` |

A `Make` is `fn(&mut Window, &mut App) -> AnyView`. Each row has a test in `registry.rs`, the asks have theirs in `asks.rs`, and two tests of `vv-desktop` fail when the whole program lacks a panel of the layouts or leaves a group of asks without answers.

A new region is a crate, a line in `register`, a feature in `crates/vv-desktop/Cargo.toml` and an entry of its own in the dev profile of the root `Cargo.toml`.

Every region is a feature of `vv-desktop`, on by default. This builds the real program with two regions only:

```sh
cargo build -p vv-desktop --bin vouy-video --no-default-features --features timeline,picture
```

Where a region is left out, its panel says "Not in this build" and the rest of the window keeps its shape.

While developing, the crates of the window are built without optimisation (`[profile.dev.package.vv-desk-*]` in `Cargo.toml`): the heavy work is in the crates below them, and a change is built several times sooner. `vouy-video --demo-ui --state colour --window 1440x900` opens the example project at a named place and size, for pictures of one part.

## Editing

A project is plain data: media, bins, sequences, tracks, clips, effects. Source files are never written to.

Every change is a `Command`, a serialisable value such as `{"op": "split", "clips": [12], "at": 48}`. The editor runs commands on a copy of the project and swaps it in when all of them worked, so a failed edit leaves nothing half done. Projects are shared through `Arc`, so a copy costs almost nothing: a track or clip that did not change is the same memory in every undo step. Undo swaps the older copy back in.

Time is counted in whole frames of the sequence. Positions inside media are kept in seconds, so media of any frame rate can be mixed.

Parameters have a definition with a kind, a range and a default in one registry. The inspector, the MCP schemas and the renderer all read it, so a new effect appears everywhere at once. A parameter can be a value, keyframes with curves, or an expression.

## Pictures

The renderer takes a project, a sequence, a time and a size, and returns a picture. It keeps no state that changes the result, so preview, export and agents see the same thing, and frames can be made in parallel.

Working values are 32-bit float RGBA with premultiplied alpha and gamma 2.4, where 1.0 is reference white (203 nits). SDR sequences use Rec.709 primaries, HDR sequences Rec.2020 with PQ or HLG on output. Compositing runs on the processor across all cores. That keeps results the same on every machine and lets a server without a GPU render. H.264 can be encoded in hardware: NVIDIA on Linux and Windows, Media Foundation on Windows, VideoToolbox on macOS. Decoding runs on the processor.

The preview renders at the size of the monitor and drops to a lower quality while playing if a frame takes too long. Finished frames are cached until something in them changes.

## Sound

The mixer works in 32-bit float stereo at 48 kHz. The sound card's clock leads playback and pictures follow it. When the output takes nothing for two seconds, say because headphones were pulled out, the film goes on from there with the next output, or without sound.

While the film stands, `Player::scrub` plays a short piece of the mix from the place a hand moved the playhead to, turned round when the hand goes backwards. One thread keeps the film mixed around the playhead and the sound output cuts the piece itself, so the newest place always wins. The thread stands still while the film starts to play, and mixing ahead after a single move waits for the picture. `Player::seek` is silent, for agents and for the program itself.

## Suggestions and assistants

Detection, planning and applying are separate. Detection writes facts about media (shots, words, faces, beats). A planner turns facts and a wish into a `Plan`: a list of commands with a reason for each. The user sees the plan and can leave steps out. Applying it is one undo step, and what lands on the timeline are ordinary clips, cuts and keyframes.

All planners run offline with rules. A language model can be connected for free-form requests. It gets the same tools as any MCP client and the same permissions.

**Kinds of film.** A recipe is a text file with parts, shares, pace, questions and checks (`crates/vv-library/data/recipes`; own ones lie in `recipes` in the data folder). It cuts footage (`planners/rough.rs`), draws cards from words (`planners/cards.rs`) or fills in a template. A broken own file is named with its line and the others still work.

**Papers.** `Project.papers` is the one stored list of the scenes, cards and shots a film is meant to have (`crates/vv-core/src/papers.rs`). It is written with commands like the timeline, and the editor itself fills in who wrote what and when. A film without footage has its papers written first and is then drawn from them.

## Agents

The MCP server works in two ways:

- When the app is open, it listens on this machine only, on a random port with a random token, and writes both to a file only the user can read. `vouy-video mcp` finds that file and connects, so an agent edits the project on the screen while the user watches.
- When it is not, `vouy-video mcp` runs the same tools without a window. It looks for the window before every call, joins it when it opens and goes on alone when it closes. What was made alone is written down in the data folder under `alone` and offered to the person (`App::film_offers`), and never takes the place of the open film.

Reading and editing are allowed from the start, because every edit can be undone. Writing files, replacing files, using the network, spending money and starting programs ask first. See [mcp.md](mcp.md).

## Threads

The window thread never waits for media, rendering or the network. Playback has its own threads, decoding and compositing share a pool. Up to three background jobs that somebody asked for run at once, and work that nobody waits for has a thread of low priority of its own. That work stands still while a film is exported and while playback drops pictures. Everything reports through `Event`s that views subscribe to.

**Long questions.** `film_check` and `reframe` run as jobs (`crates/vv-engine/src/long.rs`). They work on the film as it was when they were asked, on up to all cores, half of them during playback and a quarter during an export, and their threads step back behind whatever a person does. A call waits 40 seconds and then answers with the job. The same call goes on with it as long as the clips it looks at are the same.

**Exports** have a queue. Each film is made on a thread of its own, with its own readers and its own memory for pictures, because a read from a drive that is gone may never return. The queue watches it: after a minute without progress it says which clip it waits for, three seconds after a stop it goes on without it, and after ten minutes it gives the film up. An abandoned thread cleans up when its read returns. When a file of the film could not be read, the note of the finished export names it.

A film longer than 20 seconds is made in parts cut at cuts (`crates/vv-engine/src/parts.rs`). Each part is kept in the cache folder under a print of everything it shows, and parts are joined without encoding again while the sound is mixed once over the whole. What the print does not know counts as a change. Kept parts take at most 20 GB, and the oldest go first. The queue lies in a file: exports that were not done come back paused and never begin by themselves.

**Copied voices and faces.** Two gates stand before a service: the tools ask the list of recorded yeses on this computer (`crates/vv-engine/src/consents.rs`), and each adapter refuses what it was not expressly allowed to send (`providers/likeness.rs`). Unknown counts as copied. A yes inside a project file opens nothing.

**Light copies.** A heavy film gets a small copy in the cache folder (`crates/vv-engine/src/light.rs`). The preview reads it, the export never does. A copy that came by itself is not written into the project. One that cannot be read is left out, the original stands in for it, and it is made again.

**Search.** `Session::moments` finds what is said, how shots look, names, and what is written in the film. A thread follows every change of the project and reads new words and shots into an index, and keeps the words in the cache folder. A search never waits for that thread. It answers with what is known and says how much is still to come.

## Files

| What | Where on Linux |
| --- | --- |
| Settings, connections, encrypted keys | `~/.config/vouy-video` |
| Previews, waveforms, analysis | `~/.cache/vouy-video` |
| Downloaded models, own presets, autosaves | `~/.local/share/vouy-video` |

macOS uses `~/Library`, Windows `%APPDATA%` and `%LOCALAPPDATA%`. `VOUY_VIDEO_HOME` puts everything in one folder.

A `.vvproj` file is JSON. It is written to a temporary file first and then moved into place, so a crash cannot leave a broken project.

What a recording says about itself is in its `MediaInfo`: `start` (a count of frames, or of samples for sound files, with its rate and drop frame), `recorded` and `reel`. Projects written before have none of them until their media is read again.

Timeline files are written by the text of their format. `vv_interchange::export_for` can also write them for one program. What differs for DaVinci Resolve follows reports of its users and was not checked in the program.
