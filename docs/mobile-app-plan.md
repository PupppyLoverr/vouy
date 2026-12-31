# Vouy mobile: design and build plan

Goal: a native Vouy app for iPhone and iPad, then Android, in the folder `mobile/`. You can start tasks, watch them, answer approvals, steer and stop, talk to Vouy, and use everything the desktop app has, while the agent runs on your own server.

- **Design:** 111 screens on the [canvas](https://claude.ai/artifact/ScvNScN4kAfcNimGamPp1h) (private until shared).
- **Phone and server:** the server's phone ops are described in [phone-api.md](phone-api.md).
- **Build, test and connect a phone:** [mobile/README.md](../mobile/README.md).
- **Stores:** [app-store.md](app-store.md) has what to enter in App Store Connect and the steps left for the owner. Section 14 keeps the rules behind it, section 15 Android and everything else.
- **Nothing is reused from the old mobile app.** It was removed in `f0627f67`.

Points that still need proof are marked **Check**.

## 1. The stack

| Part | What it is |
| --- | --- |
| Screens | Rust. Every screen is a function that returns a tree of boxes, text and controls. `taffy` lays it out, `rustybuzz` breaks and places the text, with Geist bundled |
| iPhone and iPad | Swift with UIKit, as thin as possible: it paints what Rust sends, scrolls, moves sheets and pages, and gives Rust the camera, keyboard, speech, photos, notifications and Keychain. Glass is the system's own on iOS 26 |
| Widgets, Live Activity | SwiftUI, because iOS allows nothing else there |
| Bridge | UniFFI 0.32. One call, `event`, takes what happened and returns what to do |
| Network, tasks, storage | Rust: Tokio, WebSocket, rustls with the server's certificate pinned. Saved tasks and settings are JSON files in the app's folder |
| Project | Plain `.xcodeproj` (format 77, folder-synced). A build phase runs `scripts/ios/build-core.sh` |
| Swift packages | None |

**Why this one.** Zeron, whose apps this stack comes from, found that SwiftUI measured and drew the whole screen again for every streamed token. Here Rust decides what to paint and where, and sends only what changed. That gives a quick start, a small app, smooth scrolling while text streams, and one set of screens for iPhone, iPad and Android. It also means every screen can be drawn and compared with its design on Linux, without a Mac.

**One part of Zeron is not used: the sync layer.** Zeron syncs through its own cloud. Vouy has a self-hosted server and speaks ACP, so the phone is a client of that server.

## 2. Decide first

| # | Decision | State |
| --- | --- | --- |
| 1 | `ROADMAP.md` said "Try Lynx on iOS and Android" | Done: the roadmap names this stack |
| 2 | Licence. Vouy is AGPL. Its terms are widely seen as conflicting with the App Store's | **Open, owner.** `mobile/core/Cargo.toml` says AGPL-3.0-only, the repository AGPL-3.0-or-later, and the app's licence sheet says AGPL. One answer is AGPL with a written App Store exception, with consent from every outside contributor to `mobile/`. Get legal advice before release |
| 3 | Who sends push. Apple's key cannot ship inside servers other people host | Done in code: `mobile/relay` receives only sealed alerts (section 7). **Open, owner:** who hosts it, with which key |
| 4 | Apple and Google accounts, app name, bundle ID | Bundle ID `uy.vo.mobile` in the project. The desktop app is `uy.vo.app`. **Open, owner:** the accounts |
| 5 | The server change in section 4 | Done: `server/src/hub.rs` |

## 3. Scope

Everything on the canvas is in the first version:

- Connect by QR code or link, several servers, a clear screen that names the AI provider before anything is sent.
- Home, tasks, the task chat with steps, plans, side chats, approvals and questions, the inbox, history and search.
- A full composer: pictures, files, models, commands, mentions, dictation.
- Voice calls with Vouy, a teammate or everyone. Speech is recognised and spoken on the phone.
- Projects, files, changes, commits, worktrees, the browser and the simulator.
- Studio: sheets, documents, whiteboards, designs and 3D models, full screen.
- Crew, Tides and Flock.
- Extensions, skills, helpers, hooks, connectors, memory, usage, archive, runtime and import.
- Settings, accounts, team, backgrounds, light and dark (the app follows the phone's setting).
- Notifications with Allow and Don't allow, widgets, a Live Activity and a Control Center button.
- A demo mode, for people without a server, for UI tests and as a help to App Review.

**After that:** Android (section 15).

## 4. Server change: tasks outlive the connection

Done in `server/src/hub.rs`. This section is the design it follows; [phone-api.md](phone-api.md) is the contract as built.

Before it, `server/src/main.rs` started one engine per WebSocket. When the socket drops during a turn, the engine finishes alone, but:

- `heard_engine` answers `session/request_permission` with `cancelled`.
- `session/load` for that task fails with `-32000` until it ends.
- Everything said meanwhile is missed. Two devices cannot watch one task.

iOS suspends an app soon after it leaves the screen, so each of these would happen many times a day.

### New file `server/src/hub.rs`

A **run** is one engine child with one session. The hub owns runs. Connections only watch them.

```rust
struct Run {
    id: String,
    session: String,
    cwd: String,
    owner: Owner,                           // device key hash, or org email
    log: VecDeque<(u64, Arc<str>)>,         // session/update lines, numbered
    first: u64,
    next: u64,
    asks: BTreeMap<String, Ask>,            // open approvals, keyed by engine id
    turn: Option<Turn>,
    options: Value,                         // latest configOptions
    to_engine: mpsc::Sender<String>,
    watchers: broadcast::Sender<Out>,
}
```

### Protocol

The first frame stays as it is: `{"do":"hub","key":"...","v":1}`, answered with `{"ok":true,"v":1,"server":"<version>","name":"Studio Mac mini","provider":"Anthropic"}`. `name` comes from `VOUY_NAME`, or the host name. `provider` is where prompts go, or `local`. A change of provider is sent as an event. **Check** where the engine exposes the provider in use. After that, JSON text frames. ACP content is passed through unchanged inside `msg`.

| Phone sends | Hub answers |
| --- | --- |
| `{"id":1,"op":"list","cursor":null}` | `{"id":1,"ok":{"sessions":[...],"next":"..."}}`, each with `state`: `idle`, `working`, `waiting` or `failed` |
| `{"id":2,"op":"new","cwd":"..."}` | `{"id":2,"ok":{"run":"r7","session":"...","options":[...]}}` |
| `{"id":3,"op":"open","session":"...","cwd":"...","after":412}` | `{"id":3,"ok":{"run":"r7","from":413,"reset":false,"state":"working","options":[...],"cursor":"..."}}`, then the missed updates |
| `{"id":4,"op":"prompt","run":"r7","key":"<uuid>","prompt":[...]}` | `{"id":4,"ok":{"steer":false}}` at once. The end of the turn arrives as an event |
| `{"id":5,"op":"stop","run":"r7"}` | `session/cancel` to the engine |
| `{"id":6,"op":"answer","run":"r7","ask":"...","option":"..."}` | `ok`, or `gone` if already answered |
| `{"id":7,"op":"option","run":"r7","config":"...","value":"..."}` | `session/set_config_option` |
| `{"id":8,"op":"history","run":"r7","cursor":"..."}` | `_vouy/session/history` |
| `{"id":9,"op":"rename"}`, `folders`, `new_folder`, `leave` | As named. Push has its own area: `push.register`, `push.set`, `push.forget` |

| Hub sends | Meaning |
| --- | --- |
| `{"run":"r7","seq":413,"msg":{...}}` | One ACP `session/update` |
| `{"run":"r7","ask":"...","open":true,"msg":{...}}` | An approval is open, with the full request |
| `{"run":"r7","ask":"...","open":false,"by":"Mo's iPhone"}` | Answered or withdrawn |
| `{"run":"r7","turn":"start"}` / `"end"` with `stopReason` or `error` | Turn state |
| `{"list":{...}}` | One row of the task list changed |

### Rules

1. **Reconnect.** Send every line after `after`. If that line is no longer kept, answer `reset:true`: the phone clears its copy and takes everything the hub holds, using `history` for older pages.
2. **Log size.** 8 MiB per run, oldest dropped first.
3. **History.** Load with `_meta.vouy.historyPages: true`. The engine then sends only its newest page, plus a cursor (`src/acp/history_pages.zig`).
4. **No double sends.** `prompt` carries a key made on the phone. The hub remembers the last 64 per run and answers a repeat with the first result.
5. **Steering.** A prompt during a turn goes out with `_meta.vouy.steer = true`, as the desktop does.
6. **Listing.** Use one separate engine for `session/list`, closed after 60 idle seconds. The engine groups `session/list` with calls it treats differently during a turn, so never ask a busy run.
7. **Approvals.** If the owner has a device with push, keep the request open for up to 12 hours (the present `ALONE` limit), then cancel it. Otherwise cancel at once, as today, so desktop-only users see no change.
8. **Idle runs.** Close 10 minutes after the last watcher leaves with no turn running.
9. **Limit.** 16 live runs, set by `VOUY_RUNS`. Past that, close the oldest idle run. If all are busy, say so.
10. **Access.** Same checks as `engine`: `still_valid` on each ping, revocation through `org_tx`. Add an org switch `allow_mobile_app`, default on, to `org.rs`, `/admin` and the README.
11. **Approvals are never guessed.** An answer must name an `optionId` that is in the open request.

### The desktop shares the hub

Approving from the phone while the computer is on is a main use, so `do:"engine"` also gets a run behind it.

- Desktop lines still pass through byte for byte. Hub request ids are strings starting `hub-`, so they never meet the desktop's numbers.
- Replies to `hub-` ids go only to the hub. Updates and approvals go to every watcher.
- The first answer to an approval wins. A later one is dropped before it reaches the engine.
- When a watcher sends a prompt, the others get it as a `user_message_chunk`.
- If the desktop leaves during a turn, the run stays in the hub. This replaces the `alone` set.
- If the desktop then loads a run that is still working, it keeps getting today's `-32000` message. If that run is only waiting for an approval and nobody is watching, cancel the approval so it can finish.
- Small change in `app/src`: close an approval card once its tool call moves on. **Check** how the app treats an unknown notification before sending it hub events.

**Known limit.** All engines on a server run as one user with one `~/.vouy`, so `session/list` returns every member's tasks. That is true of the desktop today. The hub must send live events and push only to a run's owner. Separating the list per member is a separate change.

**Done when**
- `server/smoke.ts` passes without being edited.
- A new `server/smoke_hub.ts`, using `smoke_model.py`, passes: drop during a turn and get every line once; drop during an approval, return, answer, and the command runs; two watchers where the second answer gets `gone`; the same prompt key twice runs once; a removed device is cut off within 20 seconds; `reset` after the log is trimmed.
- `.github/workflows/server.yml` runs both.

## 5. Repository layout

```
mobile/
  core/                      the Rust library `vouy_mobile` (Swift module `vouy_core`)
    src/ui/                  boxes, text, shapes, layout, the change list, the preview renderer
    src/app/                 navigation, events and commands, server questions, saved settings, theme
    src/kit.rs               shared parts: glass, bars, rows, sheets
    src/screens/             one folder per feature, each with its own demo answers
    src/core.rs …            servers, links, tasks, transcripts, demo day
    src/bin/look.rs          draws any screen to a web page
    tests/walk.rs            opens every screen small, in light and on an iPad, and presses everything
    tests/buttons.rs         every control on every design does something
    tests/wired.rs           controls that must reach the phone (mic, share, pull)
    tests/mirror.rs          the phone is told everything that is drawn
    tests/safety.rs          links, keys and paths that must not leak or open
    tests/settings.rs        tabs, names, start, steps, light and dark, glass, motion, lock and crew look change what the app does
    tests/contract.rs        every op the app sends is in phone-api.md and answered by the server
    tests/engine.rs          layout speed of long lists
    tests/every_screen.rs    the same walk against a real server
    tests/live.rs            reconnects, certificates and approvals on a real server, by hand
    icons/                   icons only the phone uses
  assets/pictures/           crew, waves, backgrounds and demo pictures
  preview/look.sh            draws screens and compares them with design pictures
  ios/                       the Xcode project: Vouy, VouyWidgets, VouyNotify, Shots (UI test)
  relay/                     push
  licenses.ts                crates and licences
scripts/ios/                 build-core.sh, screens.txt, pick-sim.py, size.sh
.github/workflows/mobile.yml
```

`dev/mobile/` is ignored by git and held the old SwiftUI app, removed in `f0627f67`. Its API is gone.

## 6. How a screen works

```rust
impl Screen for Tasks {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let rows = cx.tasks().into_iter().map(|r| row(cx, r));
        kit::page(cx, kit::list(cx, "Tasks", 180., rows), [kit::dock(cx, Tab::Tasks, "Start a task")])
    }
}
```

- `view` runs again after every change. The new tree is laid out and compared with the last one, and only the difference goes to the phone. Rows of long lists are made only near the screen and kept.
- Everything on the main thread goes through one call: `Vouy::event(Event) -> Vec<Cmd>`. Events are taps, text, the keyboard, a notification. Commands are draw, open, close, haptics, speak, pick a photo (`src/app/device.rs`).
- `cx.get("files.list", …)` asks the server, keeps the answer and shows the old one while a new one loads. The server says `{"news":"files"}` when something changed. `cx.post` changes something and refreshes that area.
- Tasks have their own live connection in `core.rs`. A prompt is kept until the server confirms it. An approval is **never** queued: with no connection, the app says so.
- Keys live in the Keychain. They never appear in an error or a log. No panic may cross the bridge.
- Without a server, "Look around first" on the start screen opens the demo day: every op is answered from built-in data (`src/demo.rs` and the screen groups' `demo.rs`).

**Look at a screen without a Mac**

```sh
DESIGNS=/path/to/design/pictures mobile/preview/look.sh XTasks XTask
DESIGNS=/path/to/design/pictures mobile/preview/look.sh all
```

This draws the screens in Chromium and prints how many pixels differ from the design. The iPhone app takes `-screen XTasks` at launch and opens the same state.

## 7. Push and approvals

1. The phone makes an X25519 key pair. The private key goes in a Keychain group shared with `VouyNotify`.
2. The phone sends its Apple push token, public key and chosen alerts to the server with `push.register`, and its choices with `push.set`.
3. When a run needs approval, finishes or fails, and its owner is not looking at it on a phone, the server encrypts `{task, title, command, ask, options}` for that phone (X25519 and AES-GCM).
4. The server posts the token, the ciphertext and an alert type to the relay.
5. The relay signs with Apple's key and forwards it. It keeps no body and no token. It limits calls per token and per address.
6. `VouyNotify` decrypts and shows the real text. If it cannot, the alert reads "Vouy needs you".

- Lock Screen buttons: **Allow** and **Don't allow**. Allow uses `.authenticationRequired`, so the phone must be unlocked. "Always allow" exists only in the app.
- The notification shows the command. If it was shortened, there is no Allow button, only **Open**.
- Answering from the Lock Screen opens the task on the server and sends the answer. If that fails, a new alert says "Vouy couldn't send your answer" with the reason.
- Not built: reports through the relay. "Report a problem" in About opens GitHub issues instead, and the relay takes only `/push`.
- `VOUY_PUSH_RELAY` on the server names the relay. Without it the server says notifications are off. A self-hoster can run their own relay with their own app build.
- Permission is asked only when the person taps Allow notifications in Settings, never at launch.

## 8. Screens

The designs are on the canvas. Rules that hold for all of them:

1. Calm and plain: a black or white page, one thing in focus, no slogans, no stacked cards.
2. The bar at the bottom floats over a slowly drifting wave of dots. The wave takes the colour of who you talk to and rises when Vouy needs an answer.
3. Glass is for things that float: top buttons, the message box, sheets and menus. It is the system's material. Rows, bubbles, code and diffs are flat.
4. Vouy shows only its eyes. The crew are the furry characters, or simple ones if you choose so in Settings.
5. Whiteboards, websites, designs and 3D models fill the screen.
6. When Reduce Transparency is on, glass becomes solid. When Reduce Motion is on, nothing drifts.
7. All text keeps 4.5 to 1 contrast over the brightest part of what is behind it.

Behaviour that must be right:
- The transcript follows new text only while at the bottom. A drag upward stops it. A button returns.
- The keyboard and message box never cover the last line.
- Text already on screen never fades in again when scrolled back.
- Returning to the app shows the saved transcript at once, then catches up without a jump.
- iPad shows tasks and transcript side by side.

## 9. Security

- Device keys live in the Keychain as `AfterFirstUnlockThisDeviceOnly`, never in SQLite, logs or backups.
- A pinned server is checked on every connection. If the certificate changes, stop and explain. There is no "connect anyway".
- A `vouy://` link opened from elsewhere always shows the server name and asks first.
- "Remove" on a server also tells the server to forget the device (`machine.leave`) when it can reach it.
- "Open with Face ID" locks the app behind Face ID or the passcode. Allow on the Lock Screen always needs the phone unlocked.
- Model keys stay on the server. Settings, AI accounts can send a key to the server, but the phone does not keep it.
- No analytics, no crash service.
- The app switcher hides the transcript when "Hide in the app switcher" is on.

## 10. State

| Work | State |
| --- | --- |
| Server hub, tasks a phone can leave and come back to | Done (`server/src/hub.rs`). Checked by `smoke_hub.ts` and the `hub` area of `smoke_phone.sh` |
| Server ops for everything else the phone shows | Done, in `server/src/phone`. `smoke_phone.sh` has a live check for the hub and 18 of the 19 areas; `pet` is checked by `every_screen`. Contract in [phone-api.md](phone-api.md) |
| Screen engine, app frame, previews | Done |
| Screens | All 111 app screens of the design are built and drawn by the real screens. On 31 December, 102 are under 1% different from their design and 6 between 1% and 4% (XStudio 3.5%, XTablet 1.8%, XLive 1.5%, XTalkWrite 1.2%, XAsk 1.1%, XModel3 1.1%). XControl, the call where Vouy looks at the server's screen, is drawn by the core like the other call screens (0.1%). XLock, XScan and XWidgets show system surfaces (Lock Screen, camera, widgets) that the core does not draw, so their compare is not meaningful |
| Demo mode | Done: "Look around first" on the start screen. Used by the previews, the walk tests and the screenshots |
| iPhone and iPad host | Built: drawing, scrolling, sheets, keyboard, camera and code scanning, photos and files, speech, voice, Face ID, Keychain, notifications with Allow and Don't allow, Live Activity |
| Widgets, Control Center buttons, notification extension | Built (`Widgets`, `Notify`) |
| Mac builds | `mobile.yml` builds for the simulator, takes screenshots of every screen, reports size and start time, and builds for a phone without signing |
| Push relay | Written (`mobile/relay`). Needs a host and Apple's key |
| Store files | Privacy manifests, purpose strings, icon, launch screen and licence list in place. See [app-store.md](app-store.md) |
| Real phone tests, TestFlight, store | Need the Apple account and signing. No TestFlight workflow yet |
| Licence for the store build | Open, owner (section 2) |
| Android | After the iPhone app |

## 11. Tests and targets

```sh
cargo test --manifest-path server/Cargo.toml --locked
bun server/smoke.ts "$LINK"
VOUY_ENGINE=/path/to/vouy server/smoke_phone.sh
cargo test --manifest-path mobile/core/Cargo.toml --locked
(cd mobile/core && VOUY_ENGINE=/path/to/vouy cargo test --test every_screen)
xcodebuild -project mobile/ios/Vouy.xcodeproj -scheme Vouy \
  -destination 'platform=iOS Simulator,name=iPhone 17' test
```

A link works once, so make a new one for each command that pairs. `every_screen` needs `server/target/debug/vouy-server` and skips without it. [mobile/README.md](../mobile/README.md) has the details.

| Target | Value |
| --- | --- |
| Cold start to task list | Under 1 second on the oldest supported phone |
| Open a saved task | Under 200 ms to first text |
| Scrolling 600 turns while streaming | No visible hitches. Measure with a display link, as Zeron does |
| Reconnect after returning | Under 2 seconds on Wi-Fi |
| Download size | Under 40 MB |
| Accessibility | Every action works with VoiceOver and at the largest text size |

These are goals set by this plan, not measurements.

**Measured on 31 December.** Release builds of the core on a shared 4-core Linux machine, 2 servers and 2,000 tasks unless said. Times are wall clock and vary with load: each figure is a quiet run, with a loaded run in brackets where it differed. `tests/speed.rs`, `tests/weight.rs` and `long_tasks_stream_quickly` keep these with wide limits.

| What | Before | After |
| --- | --- | --- |
| Open the core and draw Home, first frame | 9.9 ms (34 ms) | 5 ms (20 ms) |
| Scroll the task list, per step: middle, slowest 1 in 20 | 24 ms, 35 ms | under 0.001 ms, 0.9 ms |
| Type a 4 KB draft, per key: middle, slowest 1 in 20 | 1.0 ms, 5.2 ms | 1.1 ms, 1.3 ms (5.1 ms) |
| Stream a 3 KB answer, per update: middle, slowest | 0.5 ms, 2.9 ms | 0.6 ms, 1.1 ms |
| Stream a 200 KB answer, per update: middle, slowest | over 200 ms by 32 KB | 3.8 ms, 12 ms |
| Memory after 8 rounds of opening 40 tasks each | grows 81 KB a round | grows 33 KB a round, closed tasks above 24 are let go; what still grows is the cache of shaped text, which empties at 6,000 strings or 400,000 glyphs |
| Cold start on a 300 ms line, round trips to the first screen | 6 (from the code: tasks waited for folders), plus one per extra page of tasks | 5, about 1.4 s: TCP, TLS, websocket, hello, then folders and tasks together, plus one per extra page |
| Bytes for that, a server with no tasks yet | not measured | 801 up, 1,723 down |
| Socket ping | every 15 s | every 25 s |
| Core wake-ups on a still Home or task list, 3 s | not measured | 0, and no redraw |
| Core library for Linux, stripped, gzip | 14.6 MB, 5.5 MB | same: fat LTO saved nothing |
| Widget extension fonts | 1.3 MB | 0.8 MB, only the faces widgets draw with |
| Icon picture on About and Face ID | 111 KB, 512 px | 26 KB, 276 px (92 pt at 3x) |

The phone stops its frame clock when nothing moves, and polls nothing in the background. The iPhone app's Release build now strips symbols from the main binary (`STRIP_STYLE = all`), which the 25.7 MB binary still held.

Measured on the Mac runner, iPhone simulator, Release:

| What | Before | Now |
| --- | --- | --- |
| App bundle | 32.9 MB | 22.9 MB |
| Main binary | 26.0 MB | 16.7 MB |
| Widgets | 2.1 MB | 1.5 MB |
| Zipped, close to the download | 11.5 MB | 10.9 MB |
| Home, first frame, 10 starts: fastest, middle | 1.17 s, 1.53 s | 1.26 s, 1.30 s |

A shared Mac runner's simulator starts apps far slower than a phone, so the start times only compare builds with each other. Measure on a real iPhone before the store build.

**On a real phone before release:** lock during a turn, Wi-Fi to cellular, kill and reopen, server restart, removed device, 5,000-line output, a command longer than the screen, right-to-left text, a small iPhone, iPad split view, two devices answering the same approval.

## 12. CI, release and risks

**CI.** `mobile.yml`: the core's unit tests and clippy on Ubuntu; on a macOS runner with Xcode 26 or later, the simulator build, screenshots of every screen, app size and start time, and an unsigned build for a phone. Not written yet: a TestFlight workflow, started by hand on `main`, that takes the next build number from App Store Connect, signs and uploads, with an App Store Connect API key in GitHub secrets. The relay holds the push key, not CI.

**Info.plist.** Camera (scan a code, photos and page scans), saving a picture to the library from the share sheet, microphone and speech (voice and dictation), Face ID (open the app), local network, URL scheme `vouy`, Live Activities, background audio for voice calls. No Bonjour: the phone finds a server only by its link. The network code is Rust, so Apple's transport rules for `URLSession` do not cover it. The pin does. The browser's web view may load plain http pages (`NSAllowsArbitraryLoadsInWebContent`).

| Risk | What to do |
| --- | --- |
| AGPL and the App Store | Decision 2. Settle it before TestFlight |
| App Review rejects the app | Section 14. The likeliest reasons are a reviewer who cannot get in, and reading the app as a remote desktop or thin client |
| The hub changes a path the desktop relies on | `smoke.ts` unedited is the gate. Ship the server change on its own first |
| Server restart during a turn | The run is lost. The phone shows "Interrupted" and keeps the text. v1 does not resume it |
| Zeron's code moves on | Pinned to one commit. Take fixes by hand |

## 13. What is left

The desktop's prompt shortcuts (`/plan`, `/goal`, `/fix`, `/test`, `/commit`, `/pr` and the rest), your own commands from `~/.vouy/commands.json`, `/retry` and `/find` are on the phone now. The Commands sheet keeps the six rows of the design first and lists the rest under them; the server puts the same words in front of the message as the desktop (`server/src/phone/commands.rs`), and the chat shows what was typed. See `knows.commands` in `docs/phone-api.md`.

Compared with the desktop app (`app/src`, its commands in `app/src/commands.rs`), these are not on the phone yet:

| Missing | Why it is not built here |
| --- | --- |
| A terminal in the project folder | Large: needs a new server op that keeps a shell open and streams it, and a screen for it |
| What you did today (`/today`) | The desktop shows it in its own panel; the phone has no sheet in the same look, and no design for one |
| Go to a message (the desktop's list of messages) | No design for it. `/find` covers searching inside one task |
| Report this reply | Needed for the stores (sections 14 and 15) |
| Choose light or dark inside the app | The app follows the phone. No design has the switch |

The settings on How Vouy works are saved where the desktop app on that computer reads them (`~/.vouy/vouy.db`), and phone tasks use them too: "Picture model" and "Speech model" in `media_generate`, "Ask several models" decides whether a phone task gets `team_ask`, and "Helpers at once" is the most Crew and Flock workers the server runs side by side for one person. "Ask before", "Usual effort", "Shorten long chats" and "Keep going" reach phone tasks as before. Only "Use the mouse and keyboard" still changes nothing for phone tasks.

Phone tasks get the desktop's `media_generate`, `document_create`, `team_ask`, `memory_manage` (admins) and `tides` tools from the server (see the tools section of `docs/phone-api.md`). A picture a task makes shows in the chat and opens full screen; speech shows as a row that plays. Tools that need the desktop itself are not offered: the background tasks panel, browser panes, computer use, iMessage, mail and phone calls.

Not useful on a phone, so left out on purpose: keyboard shortcuts, the desktop pet window and tray, screenshots of the computer and computer use, the theme editor, desktop dictation (the phone has its own), the desktop updater (the phone can update the server in Settings, Servers).

## 14. App Store

No plan can promise approval. This list removes the known reasons for rejection. It was checked against Apple's [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/), last updated 16 October 2026. Read them again before submitting.

| Rule | What it asks | What Vouy does |
| --- | --- | --- |
| 2.1(a) Completeness | A working login for the reviewer. A built-in demo can replace it only "with prior approval by Apple" | Host a review server with a sample project, a spending cap and nothing private. Give a link and QR code that work more than once, until review ends. Demo mode ("Look around first") is built and works without a server |
| 2.3.1, 2.5.19 | Describe new features in detail. No hidden features | Review notes list every screen. No remote switches that turn features on later |
| 2.5.2 | The app may not download or run code that changes its features | The agent, its commands and its extensions run on the user's server. The app only shows text, images and diffs. No extensions on the phone |
| 2.5.4 | Background modes only for their purpose | Only `audio`, for voice calls. Push does the rest |
| 3.1 | Digital goods use Apple's purchase system. No steering elsewhere | The app is free and sells nothing. No prices, upgrade text or links to paid plans, including inside server error messages |
| 4.2 | More than a repackaged website | A native app with offline reading, Lock Screen approvals and iPad layout |
| 4.2.7 | Limits on remote desktop apps. "Thin clients for cloud-based apps are not appropriate" | **Main risk.** Vouy mirrors no screen. Say so in the notes: native interface, own offline store, a server the user owns, paired from that server. Never call it a remote desktop or thin client in store text |
| 4.5.4 | Push cannot be required or used for ads without consent | Everything works without push. No marketing alerts |
| 4.8, 5.1.1(v) | Extra sign-in option, account deletion | No accounts in v1. If Google sign-in is added, add an equal private option and deletion with it |
| 5.1.2(i) | Say where personal data goes, "including with third-party AI", and get permission first | The Confirm server screen, before the first prompt, and again if the provider changes |
| 1.2 | AI content creation apps need filtering, reporting, blocking and contact details | "Report a problem" in About (GitHub issues), content rules of the chosen model. There are no other users to block. Not built yet: Report this reply on a reply |
| 5.2 | No use of others' brands without permission | Provider and connector marks come from Lobe Icons and Simple Icons and belong to their owners. No Zeron logos. Licences listed in `app/assets/licenses/phone.txt` |

**Build rule.** Uploads have needed Xcode 26 or later and the iOS 26 SDK [since 28 April 2026](https://developer.apple.com/news/upcoming-requirements/?id=04282026a). The iOS 27 SDK will probably be required in spring 2027, but Apple has not announced a date. The lowest version is iOS 26.0. CI picks the newest Xcode 26 on the macOS runner; move to Xcode 27 once the runner has it and before Apple requires it.

**Before submitting**
- [ ] Decision 2 is settled in writing. Without it, a contributor could ask Apple to remove the app.
- [x] `PrivacyInfo.xcprivacy` lists the [required reasons](https://developer.apple.com/news/upcoming-requirements/) for each API used, including by the Rust library (file timestamps, user defaults, boot time). There is no SQLite.
- [ ] Privacy answers match reality: no tracking. The push token reaches the relay, which keeps nothing. See [app-store.md](app-store.md).
- [ ] Privacy policy and support pages are live, and linked in the app.
- [ ] Encryption questions answered for TLS plus the app's own push encryption. Get advice if unsure.
- [ ] Age rating questions answered for an app that shows AI text.
- [ ] EU trader status and other account forms are complete in App Store Connect. **Check** what it asks for at that time.
- [x] Camera, photo and local network messages say why in one plain sentence. The app works if each is refused.
- [ ] Screenshots come from the real app, not the mockups.
- [ ] Tested on a clean phone, on IPv6-only Wi-Fi, with the review link, from the exact build being sent.
- [ ] The review server is watched and stays up until the answer arrives.

**Review notes:** the current text is in [app-store.md](app-store.md).

**Release order:** internal TestFlight, external TestFlight (which has its own review and finds problems early), then a phased App Store release.

## 15. Android and other platforms

| Platform | Decision |
| --- | --- |
| **iPhone, iPad** | v1, one app |
| **Android phones, tablets, foldables** | Next. Its own native app on the same Rust core |
| **Android without Google Play** | A signed APK on Vouy's GitHub releases. F-Droid later: it needs a build without Google's push library |
| **Mac, Windows, Linux** | Already covered by the desktop app. Turn off "iPhone and iPad Apps on Mac" so people get the right one |
| **Apple Vision Pro** | Leave it off until someone has tested the iPad app there |
| **Web, watch** | Not planned. Lock Screen approvals cover the main watch use |

**Stack.** Kotlin and Jetpack Compose over the same `mobile/core` library through UniFFI's Kotlin output, as Zeron does. Every screen, the server client, storage, themes and the demo are shared. Painting, gestures, key storage and push are written for Android. That is why `mobile/core` must stay free of Apple-only ideas: `Host`, `Event` and `Cmd` are the only places where the platforms differ.

**What is different**
- Lowest version Android 10 (API 29), target API 37, as in Zeron's build.
- Keys are wrapped by Android Keystore. App data is excluded from cloud backup.
- Push goes through Firebase Cloud Messaging as a data message holding only ciphertext. The app decrypts it and shows the alert. The relay needs a second sender.
- Allow and Deny on a notification require the device to be unlocked. "Hide in app switcher" uses `FLAG_SECURE`.
- System back, edge-to-edge drawing, large screens and Material motion. Vouy's colors, type and shapes stay the same, in solid colors instead of glass.

**Google Play**

| Rule | What to do |
| --- | --- |
| [Target version](https://support.google.com/googleplay/android-developer/answer/11926878): API 36 or higher since 31 August 2026 | Target 37 |
| [Testing](https://support.google.com/googleplay/android-developer/answer/14151465): personal accounts made after 13 November 2023 need 12 testers opted in for 14 days in a row before release | Use an organization account if there is one. Otherwise start the closed test as soon as there is a usable Android build |
| [AI content](https://support.google.com/googleplay/android-developer/answer/13985936): people must be able to report offensive output without leaving the app | A Report this reply action, not built yet on either platform |
| Data safety form, privacy policy, access for reviewers | Same facts and review server as for Apple |

The Google rules come from search summaries of those pages, because the pages could not be opened from where this was written. Read them before submitting.

**Done when:** the shared core's tests pass on Android, a UI test drives every screen in the demo, a live test approves a command from a locked phone, and the app passes Play's pre-launch report.
