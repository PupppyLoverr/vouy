# Vouy mobile: design and build plan

Goal: a native Vouy app for iPhone and iPad, then Android, in the folder `mobile/`. You can start tasks, watch them, answer approvals, steer and stop, talk to Vouy, and use everything the desktop app has, while the agent runs on your own server.

- **Design:** 111 screens on the [canvas](https://claude.ai/artifact/ScvNScN4kAfcNimGamPp1h) (private until shared).
- **Phone and server:** the server's phone ops are described in [phone-api.md](phone-api.md).
- **Stores:** section 14 covers the App Store, section 15 Android and everything else.
- **Nothing is reused from the old mobile app.** It was removed in `f0627f67`.

Points that still need proof are marked **Check**.

## 1. The stack

| Part | What it is |
| --- | --- |
| Screens | Rust. Every screen is a function that returns a tree of boxes, text and controls. `taffy` lays it out, `rustybuzz` breaks and places the text, with Geist bundled |
| iPhone and iPad | Swift with UIKit, as thin as possible: it paints what Rust sends, scrolls, moves sheets and pages, and gives Rust the camera, keyboard, speech, photos, notifications and Keychain. Glass is the system's own on iOS 26 |
| Widgets, Live Activity | SwiftUI, because iOS allows nothing else there |
| Bridge | UniFFI 0.32. One call, `event`, takes what happened and returns what to do |
| Network, tasks, storage | Rust: Tokio, WebSocket, rustls with the server's certificate pinned |
| Project | Plain `.xcodeproj` (format 77, folder-synced). A build phase runs `scripts/ios/build-core.sh` |
| Swift packages | None |

**Why this one.** Zeron, whose apps this stack comes from, found that SwiftUI measured and drew the whole screen again for every streamed token. Here Rust decides what to paint and where, and sends only what changed. That gives a quick start, a small app, smooth scrolling while text streams, and one set of screens for iPhone, iPad and Android. It also means every screen can be drawn and compared with its design on Linux, without a Mac.

**One part of Zeron is not used: the sync layer.** Zeron syncs through its own cloud. Vouy has a self-hosted server and speaks ACP, so the phone is a client of that server.

## 2. Decide first

| # | Decision | Recommendation | Why it blocks |
| --- | --- | --- | --- |
| 1 | `ROADMAP.md` says "Try Lynx on iOS and Android" | Replace that row with this stack | Two mobile stacks would split the work |
| 2 | Licence. Vouy is AGPL-3.0. Its terms are widely seen as conflicting with the App Store's | License `mobile/` as AGPL-3.0 with a written App Store exception. Write it fresh, and copy no Vouy code by an outside contributor without their consent. Get legal advice before release | Can block distribution |
| 3 | Who sends push. Apple's key cannot ship inside servers other people host | A small relay run by Vouy that receives only encrypted text (section 7) | Approvals are of little use without push |
| 4 | Apple and Google accounts, app name, bundle ID | `uy.vo.mobile` on both. The desktop app is `uy.vo.app`. Use organization accounts if Vouy has a company | Signing, and Play's testing rule (section 15) |
| 5 | The server change in section 4 | Do it first, in its own pull request | The phone cannot work well without it |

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
- Settings, accounts, team, backgrounds, light and dark.
- Notifications with Allow and Don't allow, widgets, a Live Activity and a Control Center button.
- A demo mode, for people without a server, for UI tests and as a help to App Review.

**After that:** Android (section 15).

## 4. Server change: tasks outlive the connection

Today `server/src/main.rs` starts one engine per WebSocket. When the socket drops during a turn, the engine finishes alone, but:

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
| `{"id":9,"op":"rename"}`, `folders`, `new_folder`, `leave`, `push_set`, `push_clear` | As named |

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
  core/                      the Rust library `vouy_core`
    src/ui/                  boxes, text, shapes, layout, the change list, the preview renderer
    src/app/                 navigation, events and commands, server questions, saved settings, theme
    src/kit.rs               shared parts: glass, bars, rows, sheets
    src/screens/             one folder per feature
    src/core.rs …            servers, links, tasks, transcripts, demo day
    src/bin/look.rs          draws any screen to a web page
    tests/walk.rs            opens every screen at three sizes and presses everything
    icons/                   icons only the phone uses
  assets/pictures/           crew, waves and backgrounds
  preview/look.sh            draws screens and compares them with design pictures
  ios/                       the Xcode project
  relay/                     push
scripts/ios/build-core.sh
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

**Look at a screen without a Mac**

```sh
DESIGNS=/path/to/design/pictures mobile/preview/look.sh XTasks XTask
DESIGNS=/path/to/design/pictures mobile/preview/look.sh all
```

This draws the screens in Chromium and prints how many pixels differ from the design. The iPhone app takes `-screen XTasks` at launch and opens the same state.

## 7. Push and approvals

1. The phone makes an X25519 key pair. The private key goes in a Keychain group shared with `VouyNotify`.
2. The phone sends its Apple push token, public key and chosen alerts to the server with `push_set`.
3. When a run needs approval, finishes or fails, and its owner is not looking at it on a phone, the server encrypts `{task, title, command, ask, options}` for that phone (X25519 and AES-GCM).
4. The server posts the token, the ciphertext and an alert type to the relay.
5. The relay signs with Apple's key and forwards it. It keeps no body and no token. It limits calls per token and per address.
6. `VouyNotify` decrypts and shows the real text. If it cannot, the alert reads "Vouy needs you".

- Lock Screen buttons: **Allow once** and **Deny**. Both use `.authenticationRequired`, so the phone must be unlocked. "Always allow" exists only in the app.
- The notification shows the command. If it was shortened, there is no Allow button, only **Open**.
- Answering from the Lock Screen gets one short connection to the hub. If that fails, say "Not sent. Open Vouy to answer."
- Reports go to the same relay at `/report`, and on to a mailbox. The app shows the exact text before sending. This is the only case where the relay receives readable text.
- `VOUY_PUSH_URL` lets a self-hoster use another relay with their own app build. Empty turns push off.
- Ask for permission after the first task is sent, not at launch.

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
- "Remove server" also tells the server to forget the device. Today only `vouy-server remove` on the server can.
- "Require Face ID to approve" also covers approvals from the Lock Screen: the system asks for the unlock there.
- Model keys stay on the server. The app never asks for one.
- No analytics, no crash service.
- The app switcher hides the transcript when "Hide in app switcher" is on.

## 10. State

| Work | State |
| --- | --- |
| Server hub, tasks a phone can leave and come back to | Done, both live checks pass |
| Server ops for everything else the phone shows | Done. All 20 live checks and 130 tests pass. See [phone-api.md](phone-api.md) |
| Screen engine, app frame, previews | Done |
| Screens | In progress |
| iPhone host, widgets, Mac builds on GitHub Actions | In progress |
| Push relay | Written with the server ops. Needs a host and Apple's key |
| Real phone tests, TestFlight, store | Needs the Apple account |
| Android | After the iPhone app |

## 11. Tests and targets

```sh
cargo test --manifest-path server/Cargo.toml --locked
bun server/smoke.ts "$LINK"
VOUY_ENGINE=/path/to/vouy server/smoke_phone.sh
cargo test --manifest-path mobile/core/Cargo.toml --locked
xcodebuild -project mobile/ios/Vouy.xcodeproj -scheme Vouy \
  -destination 'platform=iOS Simulator,name=iPhone 17' test
```

A link works once, so make a new one for each command that pairs.

| Target | Value |
| --- | --- |
| Cold start to task list | Under 1 second on the oldest supported phone |
| Open a saved task | Under 200 ms to first text |
| Scrolling 600 turns while streaming | No visible hitches. Measure with a display link, as Zeron does |
| Reconnect after returning | Under 2 seconds on Wi-Fi |
| Download size | Under 40 MB |
| Accessibility | Every action works with VoiceOver and at the largest text size |

These are goals set by this plan, not measurements.

**On a real phone before release:** lock during a turn, Wi-Fi to cellular, kill and reopen, server restart, removed device, 5,000-line output, a command longer than the screen, right-to-left text, a small iPhone, iPad split view, two devices answering the same approval.

## 12. CI, release and risks

**CI.** `mobile.yml`: Rust tests on Ubuntu, app build, screenshots of every screen, app size and start time on a macOS runner with Xcode 26 or later. `testflight.yml`: started by hand on `main`, takes the next build number from App Store Connect, signs, uploads and waits for processing. Secrets: `AC_API_KEY_P8`, `AC_API_KEY_ID`, `AC_API_ISSUER_ID`. The relay holds the push key, not CI.

**Info.plist.** Camera (scan a code, take a photo), photos, microphone and speech (voice calls and dictation), Face ID, local network ("Connect to your Vouy server on this network"), URL scheme `vouy`. Background audio only during a call. The network code is Rust, so Apple's transport rules for `URLSession` do not cover it. The pin does.

| Risk | What to do |
| --- | --- |
| AGPL and the App Store | Decision 2. Settle it before TestFlight |
| App Review rejects the app | Section 14. The likeliest reasons are a reviewer who cannot get in, and reading the app as a remote desktop or thin client |
| The hub changes a path the desktop relies on | `smoke.ts` unedited is the gate. Ship the server change on its own first |
| Server restart during a turn | The run is lost. The phone shows "Interrupted" and keeps the text. v1 does not resume it |
| Zeron's code moves on | Pinned to one commit. Take fixes by hand |

## 14. App Store

No plan can promise approval. This list removes the known reasons for rejection. It was checked against Apple's [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/), last updated 16 October 2026. Read them again before submitting.

| Rule | What it asks | What Vouy does |
| --- | --- | --- |
| 2.1(a) Completeness | A working login for the reviewer. A built-in demo can replace it only "with prior approval by Apple" | Host a review server with a sample project, a spending cap and nothing private. Give a link and QR code that work more than once, until review ends. Demo mode is an extra, not the main way in |
| 2.3.1, 2.5.19 | Describe new features in detail. No hidden features | Review notes list every screen. No remote switches that turn features on later |
| 2.5.2 | The app may not download or run code that changes its features | The agent, its commands and its extensions run on the user's server. The app only shows text, images and diffs. No extensions on the phone |
| 2.5.4 | Background modes only for their purpose | None in v1. Push does the work |
| 3.1 | Digital goods use Apple's purchase system. No steering elsewhere | The app is free and sells nothing. No prices, upgrade text or links to paid plans, including inside server error messages |
| 4.2 | More than a repackaged website | A native app with offline reading, Lock Screen approvals and iPad layout |
| 4.2.7 | Limits on remote desktop apps. "Thin clients for cloud-based apps are not appropriate" | **Main risk.** Vouy mirrors no screen. Say so in the notes: native interface, own offline store, a server the user owns, paired from that server. Never call it a remote desktop or thin client in store text |
| 4.5.4 | Push cannot be required or used for ads without consent | Everything works without push. No marketing alerts |
| 4.8, 5.1.1(v) | Extra sign-in option, account deletion | No accounts in v1. If Google sign-in is added, add an equal private option and deletion with it |
| 5.1.2(i) | Say where personal data goes, "including with third-party AI", and get permission first | The Confirm server screen, before the first prompt, and again if the provider changes |
| 1.2 | AI content creation apps need filtering, reporting, blocking and contact details | Report this reply, support contact in Settings, content rules of the chosen model. There are no other users to block. Explain this in the notes |
| 5.2 | No use of others' brands without permission | Provider names as plain text. No provider or Zeron logos. MIT and font notices under Licences |

**Build rule.** Uploads have needed Xcode 26 or later and the iOS 26 SDK [since 28 April 2026](https://developer.apple.com/news/upcoming-requirements/?id=04282026a). The iOS 27 SDK will probably be required in spring 2027, but Apple has not announced a date. Build with Xcode 27 from the start, with iOS 26 as the lowest version.

**Before submitting**
- [ ] Decision 2 is settled in writing. Without it, a contributor could ask Apple to remove the app.
- [ ] `PrivacyInfo.xcprivacy` lists the [required reasons](https://developer.apple.com/news/upcoming-requirements/) for each API used, including by the Rust library and SQLite.
- [ ] Privacy answers match reality: no tracking. The push token and report text reach the relay, so declare them.
- [ ] Privacy policy and support pages are live, and linked in the app.
- [ ] Encryption questions answered for TLS plus the app's own push encryption. Get advice if unsure.
- [ ] Age rating questions answered for an app that shows AI text.
- [ ] EU trader status and other account forms are complete in App Store Connect. **Check** what it asks for at that time.
- [ ] Camera, photo and local network messages say why in one plain sentence. The app works if each is refused.
- [ ] Screenshots come from the real app, not the mockups.
- [ ] Tested on a clean phone, on IPv6-only Wi-Fi, with the review link, from the exact build being sent.
- [ ] The review server is watched and stays up until the answer arrives.

**Review notes, to adapt:** "Vouy is a native client for an AI agent that runs on a computer the user owns. It does not show or control a screen. Scan the attached code to reach our review server. It works repeatedly. Open 'aurora', send 'Run the tests', and approve the command when asked. Code runs only on the server. The app has no accounts, purchases or ads. Reply menu, Report this reply sends a report to us."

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
| [AI content](https://support.google.com/googleplay/android-developer/answer/13985936): people must be able to report offensive output without leaving the app | The same Report this reply |
| Data safety form, privacy policy, access for reviewers | Same facts and review server as for Apple |

The Google rules come from search summaries of those pages, because the pages could not be opened from where this was written. Read them before submitting.

**Done when:** the shared core's tests pass on Android, a UI test drives every screen in the demo, a live test approves a command from a locked phone, and the app passes Play's pre-launch report.
