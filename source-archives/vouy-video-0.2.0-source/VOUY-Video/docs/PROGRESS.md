# Progress log

Times are UTC on 23 December 2026.

| Time | What happened |
| --- | --- |
| 13:55 | Work began. Read the repository, its licence (AGPL-3.0-or-later) and its rules. |
| 14:05 | Rattle was ruled out: it is a research preview for x86-64 Linux with no GUI support, and its authors ask people not to use it in production. The app uses Rust and GPUI. |
| 14:10 | FFmpeg builds as a trimmed static library. A GPUI test window draws streaming pictures on this machine. |
| 14:14 | Research notes finished: editors, AI editors, motion and colour maths, MCP, providers, licensed assets, feature matrix. |
| 14:24 | The core editing engine works: 36 tests, among them 21,000 random edits that must never break a project and must undo exactly. |
| 14:41 | The engine session (playback, export queue, jobs, autosave, tracking, proxies) is written. |
| 15:05 | More than 100 agent tools, live resources, workflow prompts and the command line are written. The media, compositing, text, effects, audio, MCP protocol and desktop crates are nearly done. |
| 15:32 | First full run with real parts: every exported frame comes back in its place, playback, crash recovery, relinking and cancelling work. An outside MCP client edits the project that is open in the app, over standard input and HTTP. |
| 16:45 | The films are being made with the editor and bring back a list of real faults. Fixed so far: sound of any length, planet effect without shimmer, large still layers kept in memory, curves as pairs, wrong fields refused by name in scripts too, a stencil clip no longer drawn itself, bars and confidence with the beats, memory use that follows what is free. `call --open` edits in the open window from a terminal. 47 engine, tool and command line tests pass. |
| 18:01 | The panels (inspector, colour, mixer, sound, keyframes, library, captions, assistant, connections, export queue) run together in one window. 310 desktop tests pass. A film exported from the window plays and is right. |
| 18:25 | In the window, "Turn this footage into a cinematic one-minute documentary..." gives a plan with a switch for each step, and applies it as one step that can be undone: 17 shots from 9 files, 15 of 16 cuts on the beat. The media engine is finished with 38 tests. The five minute documentary and the hard-cut reel are in their final renders. New: settings that follow the sound, shorter caption lines, titles that hold one edge still. |
| 18:55 | The library is finished: 410 sounds, 35 pieces of music, 69 titles, 14 templates, 60 transitions, 52 looks. The hard-cut reel is rendered: 164 picture clips in 64 seconds. |
| 19:24 | The whole app compiles for Windows. Noise, shake and grain now go on over a cut instead of starting again. Double-clicking a title types into it with a live picture. |
| 19:46 | The five minute documentary (5:02) and the motion graphics film are rendered. After a ripple edit without room, later clips are in step again from the next gap on. HDR presets write 10-bit VP9, which players and YouTube accept. 311 desktop tests pass. |
| 20:12 | The Windows program starts under Wine and draws its window. |
| 20:23 | A first Linux package is made and runs: one file of 36 MB, 81 MB on disk. |
| 20:28 | Fixed after the notes of the film makers: parallel layers keep their order when a 3D camera turns, very long shapes are no longer cut off, exports carry chapters from markers, agents are told when a clip came out shorter or a title still holds its example text. |
| 20:39 | 654 libraries compared with the RustSec list: no known vulnerability. Tempo and beats are right on 38 real songs. |
| 20:44 | The guided tour (3:02) is rendered, recorded in the real app and edited with it. |
| 20:47 | The vertical clip (0:28) is rendered. The documentary has a clearer voice. |
| 21:15 | Five reviews are done. Fixed in the last hour: wrong pictures from films with an uneven frame rate, portrait phone films turned twice, clicks between whole files, the high shelf of the equaliser, slow effects in silence, exports that missed their loudness without a word, text of failed exports. |
| 21:30 | Every engine test suite ran on the final source. Seven tests found something: an agent's first call to a connected server could be cancelled by the start of that same server, damaged files with huge numbers, clips after a change of frame rate, false music sections, two requests in plain words that went the wrong way. Fixed. |
| 21:55 | The launch film is finished: 1:26, rendered in four parts and joined. A project that is moved to another folder still finds its media. Every test of the core passes on the final source. |
| 22:05 | The final program is built and packaged for Linux: AppImage 38 MB, tar.gz 40 MB, .deb 31 MB. The packaged program opened a moved project, played it, and served an outside agent that made and exported a film. |
| 22:27 | 1,044 tests pass. Benchmarks measured. The first run had flattered one number: a layer replaced the picture under it. The script is corrected. The overview page is ready. No package for Windows or macOS. |

## Version 0.2.0, 24 and 25 December 2026

| Time | What happened |
| --- | --- |
| 24 Dec | The window is drawn anew around the film. A person or an AI can hold the whole film, a scene or a time span, and the program refuses everybody else there. |
| 24 Dec | The built-in AI works with a key of your own. It plans a film, asks for a yes, cuts it scene by scene, checks it and repairs what the checks find. |
| 24 Dec | Recipes for 27 kinds of film, and five more for an AI, films from a script or a table, words in 99 languages, exports that go on after a stop. |
| 25 Dec | Fish Audio, Higgsfield, ElevenLabs and others as services, tried against a stand-in. Room echo, titles and chapters for an upload. The window is polished. |
| 25 Dec | New films made with the program: a launch film, a teaser in two shapes and six examples. |
| 25 Dec | Packages of 0.2.0 for Linux and Windows. The Windows one was tried under Wine only. |
