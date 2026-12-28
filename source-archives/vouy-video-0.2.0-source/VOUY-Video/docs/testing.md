# Testing

```bash
scripts/build-ffmpeg.sh linux     # once
cargo test --workspace
```

| Where | What it checks |
|---|---|
| `vv-core` unit tests and `tests/` | Every edit, undo and redo. Random edits on random projects must keep the rules of a project and undo exactly. Saving, recovery, old and damaged files. |
| `vv-media/tests` | Reading, seeking to exact frames, encoding, formats, damaged files. Files are made by the tests. `recording.rs`: start timecode, date and reel of MOV, MP4, MXF and broadcast sound files, and of the note a Sony camera writes. Damaged descriptions do no harm. |
| `vv-core/tests/borders.rs` | Two agents with a scene each make thousands of random edits, also inside compound clips that are shown twice. What lies outside their scenes must stay as it was. `ROUNDS` makes it long. |
| `vv-render/tests` | Compositing, type, effects, generators, transitions, colour. Known values, no NaN, the same picture every time. |
| `vv-audio` tests | Mixing, effects, loudness, time stretch, music and sound making. |
| `vv-ai/tests` | Shots, speech, beats, faces, the plans of smart edits. `languages.rs` measures speech in many languages when it is given recordings and models. `moments.rs`: searching footage and film for phrases, looks and names, in several scripts, and one picture for each different shot. |
| `vv-interchange/tests` | Round trips of every format. Hostile files. Known timecodes, drop frame too, come back equal through each format and for each program. |
| `vv-mcp/tests` | The protocol over standard input and HTTP, all supported versions, random messages. |
| `vv-connect` tests | Providers and servers that are played by small local programs. No test talks to a paid service. |
| `vv-engine/tests/real.rs` | Real files through the whole engine: import, playback, speed, export, recovery, relink, cancel. |
| `vv-engine/tests/scrub.rs` | What is heard while the playhead is moved by hand: the right place, no clicks, nothing stale, silence afterwards. No sound card is needed. Two ignored tests measure films named in `SCRUB_FILMS`. |
| `vv-engine/tests/pictures.rs` | The small pictures along a clip show the right moment. The films show their own frame number, read back at five zooms, at several speeds and reversed. |
| `vv-engine/tests/asked.rs` | Stabilise, track, lining up cameras and relinking carry the name of whoever asked, and are refused before the work starts when the part is held by somebody else. |
| `vv-engine/tests/in_step.rs` | Sound and picture stay together. Films with flashes and beeps are exported at six frame rates from sources of many kinds, and the `ffmpeg` program says when each is seen and heard. A film of ten minutes runs with `-- --ignored`. |
| `vv-engine/tests/moments.rs` | Searching the open project while it changes. Words are read in the background and kept. |
| `vv-engine/tests/heavy.rs` | Numbers for the benchmarks: heavy films with and without a light copy, and an export with thirty files waiting. Not run by themselves. |
| `vv-engine` unit tests | An export whose reader hangs says so, can be stopped, and the queue goes on. An export without some of its files names them. Heavy films get their light copy, and a damaged one is never shown. |
| `vv-tools/tests/agent.rs` | The agent tools: a film from nothing to a file, permissions, dry runs, errors. |
| `vv-tools/tests/answers.rs` | An agent that read the film once and then follows the answers knows the film as a new reading shows it: after each editing tool, and on random films with others at work (`ROUNDS`). Old lists of words are refused. |
| `vv-tools/tests/recipes.rs`, `own_recipes.rs`, `cards.rs` | Recipes are listed, read, saved and followed, own ones too. A broken one is named with its line. A script alone makes a film, in several shapes. |
| `vv-library/tests/charts.rs`, `vv-tools/tests/tables.rs` | The figures of a chart equal the file, for odd files too. Each title drawn again in 9:16 equals one made in 9:16. |
| `vv-tools/tests/consent.rs` | No copied voice, unknown voice or lip sync reaches a service, whoever asks and by whichever tool. |
| `vv-media/tests/parts.rs`, `vv-engine/tests/parts.rs`, `vv-cli/tests/parts.rs` | Films joined from parts equal films made in one go. A change makes only the parts new that show it. An export that was killed goes on with the rest. |
| `vv-core/tests/papers.rs` | The scene cards of a film: who may write what, undo, and what an agent cannot claim. |
| `vv-tools/tests/film_check.rs`, `sight.rs` | Each planted fault is found and a clean film has none. A square of the grid is the place that it shows, in wide and tall films. |
| `vv-cli/tests/agent.rs` | The real program as an agent's app starts it: standard input, HTTP with its token, the bridge to an open window, film scripts. |
| `vv-desk-*` unit tests | The parts of the window, a crate for each: commands, shortcuts, the timeline, the tools, the words in the bottom line. The keys in the manual must be the keys that work. |
| `vv-desktop/tests` | `keys.rs`: the names and keys of all commands against the design and `docs/shortcuts.md`. `states.rs`: each picture of the design opens as a demo state with its own film. `design_rules.rs`: reads the source of the window for sizes, colours and names outside the design. What is left is counted, and a count may only go down. |

## Last run

24 December 2026, on Linux, everything below the window: 1,414 tests passed, none failed, and 20 that take long or only measure did not run. The tests of the window, all `vv-desk*` crates, last ran earlier that day, before recipes, charts and exports in parts came in: 851 passed and none failed, and 3 did not run.

The eight tests in `languages.rs` do nothing without recordings and models, and count as passed then.

Not run: the tests on Windows and macOS.

## A long run

```bash
scripts/steadiness.py vouy-video-mcp film.vvproj --minutes 60 --folder footage --work out
```

It edits, takes back, plays, scrubs, searches, looks, listens and exports parts of a film for as long as it is told, and never saves it. Every 20 seconds it writes down memory, open files, threads and the time that one and the same reading takes. At the end it compares the last third with the second one, says what grew, and ends with 1 when that was more than the limits in the script. It needs Linux.

## Sound against picture

24 December 2026, on Linux. Each film of about 48 seconds joins 28 clips: sources at 23.976, 25, 29.97, 30, 50 and 59.94 frames, speeds of 1.1, 1.15 and 0.5, sound that starts late or ends early or late, sound files at 44.1 and 48 kHz, and clips that end on the last frame of their file. The numbers say how long after its beep a flash is seen, in milliseconds.

| Film | Near the start | Middle | Last second | Most | One frame |
|---|---|---|---|---|---|
| 23.976 | 0.0 | 3.3 | -0.1 | 39.0 | 41.7 |
| 25 | 0.0 | 6.6 | 0.0 | 36.5 | 40.0 |
| 29.97 | 0.0 | 5.4 | 0.0 | 31.4 | 33.4 |
| 30 | 0.0 | 8.1 | 0.0 | 32.2 | 33.3 |
| 50 | 0.0 | 3.0 | 0.0 | 18.8 | 20.0 |
| 60 | 0.0 | 5.7 | 0.0 | 15.6 | 16.7 |
| 29.97, ten minutes | 31.1 | 11.3 | 0.3 | 31.7 | 33.4 |

These are the MP4 films. MOV gives the same numbers and WebM differs by up to 0.5 ms. Sources at the rate of the film are at most 0.5 ms off. A source at another rate has flashes between two frames of the film. They are seen in the second one, so the distance can grow to almost a frame. It does not grow with time.

## The official MCP conformance suite

```bash
vouy-video mcp --headless --http 127.0.0.1:7431 --token test &
npx @modelcontextprotocol/conformance server --url http://127.0.0.1:7431/mcp
```

## The window

Needs an X screen. Without one, use Xvfb and a software Vulkan driver such as lavapipe:

```bash
Xvfb :95 -screen 0 1680x1050x24 &
DISPLAY=:95 VOUY_VIDEO_HOME=/tmp/vouy-test vouy-video --demo-ui
```

`--demo-ui` opens a demo film. `--state NAME` with it shows one state of the design, such as `17-colour`, and `--dark` or `--light` sets the look. The names are in `crates/vv-desktop/src/demo.rs`.

`VOUY_VIDEO_HOME` puts settings, cache and data into a folder of its own. `VOUY_VIDEO_NO_SOUND=1` runs without a sound device.

## Libraries and licences

Checked on 23 December 2026 against `Cargo.lock`:

- **Security**: 654 Rust libraries were compared with the [RustSec](https://rustsec.org) advisory list of that day. No known vulnerability. Five are marked as no longer maintained: `paste`, `ttf-parser`, `zbus_names`, `zvariant` and `zvariant_derive`. All five come in through other libraries. `cargo audit` repeats the check.
- **Licences**: all are permissive (MIT, Apache 2.0, BSD, ISC, Zlib, Unicode, CC0, BSL, CDLA-Permissive) or MPL 2.0 (`cbindgen`, `dwrote`, `option-ext`). FFmpeg is built with x264, so it is under the GPL 3. That fits the AGPL 3 of this repository.
- Every package carries the texts: `scripts/licenses.sh` collects them, and [THIRD-PARTY.md](../packaging/THIRD-PARTY.md) lists the fonts, models, sounds and pictures.
