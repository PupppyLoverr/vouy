# Vouy for iPhone: one-shot build plan

Goal: a native iPhone and iPad app for Vouy on the stack Zeron uses for its own. You can start tasks, watch them, answer approvals, steer and stop, while the agent runs on your server.

Read against `vouy` main `64926b5a` (v0.1.51) and `zeronsh/zeron` `77a11caf`. Everything stated about either comes from reading code at those commits. Nothing here has been built or run yet. Points that still need proof are marked **Check**.

To run this in one go, give an agent the brief in section 13 on a Mac with Xcode, after the decisions in section 2.

## 1. The stack

| Part | Zeron | Vouy |
| --- | --- | --- |
| UI | Swift, UIKit. SwiftUI only in the Live Activity extension | Same. SwiftUI only if a widget is added |
| Transcript | Rust measures and lays out every row. Swift paints the runs with CoreText | Same, from Zeron's code |
| Core | Rust static library, `crates/mobile` | `mobile/crates/vouy-mobile` |
| Bridge | UniFFI 0.32, generated Swift committed to the repo | Same |
| Text | `rustybuzz`, ICU segmenter, bundled Geist | Same crates, copied |
| Markdown, code | `pulldown-cmark`, `tree-sitter` | Same crates, copied |
| Project | Plain `.xcodeproj` (format 77, folder-synced). A build phase runs `scripts/ios/build-core.sh` | Same |
| Targets | iOS 26.0, iPhone and iPad, Swift 5 language mode, Xcode 26 or later | Same |
| Swift packages | One, WebRTC, for voice | None. Voice is not in v1 |
| Tests | `cargo test`, XCTest, XCUITest, a live-stack test | Same, using Vouy's `smoke_model.py` |
| Release | GitHub Actions to TestFlight with an App Store Connect key | Same |

The rule that matters most in Zeron's design: **Rust decides what to paint and where. Swift paints, scrolls and handles touch.** Their notes say an earlier SwiftUI version was dropped because it re-measured and re-rendered the screen on every streamed token.

**One part is not copied: the sync layer.** Zeron syncs through its own cloud (Loro documents, a Cloudflare edge). Vouy has a self-hosted server and speaks ACP. `docs/remote-engine.md` already calls the phone "a thin ACP client", so that is what this builds.

Sources: [iOS README](https://github.com/zeronsh/zeron/blob/main/apps/ios/README.md), [mobile rewrite notes](https://github.com/zeronsh/zeron/blob/main/docs/mobile-rewrite.md), [mobile crate](https://github.com/zeronsh/zeron/tree/main/crates/mobile), [build script](https://github.com/zeronsh/zeron/blob/main/scripts/ios/build-core.sh), [licence](https://github.com/zeronsh/zeron/blob/main/LICENSE).

## 2. Decide first

| # | Decision | Recommendation | Why it blocks |
| --- | --- | --- | --- |
| 1 | `ROADMAP.md` says "Try Lynx on iOS and Android" | Replace that row with this stack | Two mobile stacks would split the work |
| 2 | Licence. Vouy is AGPL-3.0. Its terms are widely seen as conflicting with the App Store's | License `mobile/` as AGPL-3.0 with a written App Store exception. Write it fresh, and copy no Vouy code by an outside contributor without their consent. Get legal advice before release | Can block distribution |
| 3 | Who sends push. Apple's key cannot ship inside servers other people host | A small relay run by Vouy that receives only encrypted text (section 7) | Approvals are of little use without push |
| 4 | Apple team, app name, bundle ID | `uy.vo.mobile`. The desktop app is `uy.vo.app` | Signing |
| 5 | The server change in section 4 | Do it first, in its own pull request | The phone cannot work well without it |

## 3. Scope

**In v1**
- Connect by QR code, pasted link or Google sign-in. Several servers.
- Task list by project, search, new task, new project folder.
- Live transcript: markdown, code, thinking, tools, diffs, plan, notices, errors.
- Message box: send, steer, stop, images, slash commands, model and mode.
- Approvals in the app and from the Lock Screen.
- Push for: needs approval, finished, failed.
- Offline reading of tasks already opened. All 11 Vouy themes. iPad split view.
- A demo mode, for App Review and UI tests.

**Later:** voice, terminals (the server has no terminal action), file browser and Review, Tides, Crew, Glide, Android, and connecting to a desktop with no server.

**Why not the desktop's own local server?** `remote_server.rs` offers `POST /api/task`, which runs one prompt and returns one reply. It has no streaming and no approvals, and it speaks plain HTTP on the local network.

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

The first frame stays as it is: `{"do":"hub","key":"...","v":1}`, answered with `{"ok":true,"v":1,"server":"<version>"}`. After that, JSON text frames. ACP content is passed through unchanged inside `msg`.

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
  Cargo.toml                 own workspace, own lock file
  LICENSE-APP-STORE.md
  THIRD_PARTY_NOTICES.md
  vendor/zeron/              copied at 77a11caf, with its LICENSE
    text/  markdown/  syntax/  veil/
  crates/
    vouy-link/               server client: links, TLS pin, hub, store
    vouy-mobile/             UniFFI library: state, transcript layout, themes
    vouy-mobile-bindgen/
  ios/
    Vouy.xcodeproj
    CoreFFI/
    Vouy/
      App/  Core/  Design/  Connect/  Tasks/  Task/
      Transcript/  Composer/  Settings/  Debug/  Resources/
    VouyNotify/              notification service extension
    VouyTests/  VouyUITests/
  push-relay/                the small push relay
scripts/ios/build-core.sh
.github/workflows/mobile.yml
.github/workflows/testflight.yml
```

`dev/mobile/` is ignored by git and held the old SwiftUI app, removed in `f0627f67`. Its API is gone. Use it only for ideas: `git show 349f295c:dev/mobile/ios/...`.

### What to take from Zeron (MIT, keep the notice)

| Zeron path | Lines | How |
| --- | --- | --- |
| `crates/text` | 3,639 | Copy. No Zeron dependencies |
| `crates/markdown` | 4,383 | Copy. Only `pulldown-cmark` |
| `crates/syntax` | 1,438 | Copy. 25+ grammars, so trim the list if the app gets too large |
| `crates/veil` | 484 | Copy. No dependencies. The fade on new text |
| `crates/mobile/src/layout/{mod,display,style,markdown}.rs` | 2,303 | Adapt. Remove math (`zatex`) and agent visuals |
| `crates/mobile/src/layout/{rows,tools}.rs` | 2,431 | Rewrite. Tied to Zeron's message types. Keep the approach |
| `crates/client`, `doc`, `proto`, `sync` | 50,000+ | Do not take. This is Zeron's cloud sync |
| iOS `Transcript/`, without `VisualView` | 1,929 | Adapt to `vouy_core` types |
| iOS `Core/Fonts.swift`, `Design/{EdgeFade,Toast}.swift` | 342 | Adapt |
| iOS `Composer/`, `Session/` | ~4,400 | Reference only. Vouy's design differs |
| `scripts/ios/build-core.sh`, `testflight.yml` | | Adapt. Drop the Luau steps, change IDs and team |
| Zeron name, logo, brand marks, wallpaper | | Do not take |

**Check, first task of phase 0:** the four copied crates compile and pass their tests alone in the new workspace. Their manifests show no other Zeron crates, but this has not been run.

## 6. Rust core

### `vouy-link`

Tokio, `tokio-tungstenite` 0.28, `tokio-rustls` 0.26 with `ring`, `rusqlite` bundled. Same versions as the desktop app.

- **Links.** `vouy://host:7332/?code=..&pin=..`, the same with `?token=`, and `https://host/#token=..`. Follow the rules in `app/src/remote_engine.rs` and copy its test cases: with a pin, accept only that certificate; without one, use web roots.
- **Connection.** One hub socket per server. Client pings every 15 seconds, gives up after 50 silent. Retry after 0.5, 1, 2, 4, 8, then every 15 seconds, with jitter. Retry at once when the app returns or the network changes.
- **Store.** SQLite in Application Support, using complete-until-first-unlock file protection: servers without keys, task rows, transcript lines with `seq`, drafts and the outbox. Cap it at 200 MB and drop the oldest tasks first.
- **Outbox.** A prompt is saved before it is sent and removed when the hub confirms its key. An approval is **never** queued: with no connection, say so.

### `vouy-mobile`

- `session.rs`: a plain function from ACP updates to items, following the table in `docs/acp-client.md` (`User`, `Agent`, `Thought`, `Tool`, `Plan`, `Notice`, `Error`). Record real update streams from `smoke_model.py` as test files.
- `rows.rs`: items to rows. Consecutive `read` and `search` calls merge into one, as on the desktop. Diffs open inside the row.
- `theme.rs`: the maths in `app/src/theme.rs` and its 11 presets, without GPUI. Test every text color at 4.5 to 1.
- Layout runs on its own thread. Swift gets at most one "frame ready" per screen refresh.

### What Swift sees

```rust
uniffi::setup_scaffolding!("vouy_core");

#[uniffi::export(with_foreign)]
pub trait KeyVault: Send + Sync {            // Keychain, on the Swift side
    fn get(&self, server: String) -> Option<String>;
    fn set(&self, server: String, key: String) -> bool;
    fn remove(&self, server: String);
}

#[uniffi::export(with_foreign)]
pub trait CoreListener: Send + Sync {
    fn tasks_changed(&self);
    fn task_changed(&self, task: String);
    fn connection_changed(&self, server: String);
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn new(config: CoreConfig, vault: Arc<dyn KeyVault>, listener: Arc<dyn CoreListener>) -> CoreResult<Arc<Self>>;
    pub fn demo(config: CoreConfig, listener: Arc<dyn CoreListener>) -> Arc<Self>;     // constructor
    pub fn read_link(&self, link: String) -> CoreResult<LinkPreview>;                  // shown before connecting
    pub async fn connect(&self, link: String, device_name: String) -> CoreResult<ServerView>;
    pub fn servers(&self) -> Vec<ServerView>;
    pub fn remove_server(&self, id: String);
    pub fn tasks(&self) -> Vec<ProjectView>;
    pub fn search(&self, text: String) -> Vec<TaskRow>;
    pub async fn new_task(&self, server: String, cwd: String) -> CoreResult<Arc<TaskHandle>>;
    pub fn open_task(&self, id: String) -> CoreResult<Arc<TaskHandle>>;
    pub async fn new_folder(&self, server: String, name: String) -> CoreResult<String>;
    pub async fn set_push(&self, target: PushTarget) -> CoreResult<()>;
    pub fn on_foreground(&self);
    pub fn on_background(&self);
    pub fn network_changed(&self, online: bool);
}

#[uniffi::export]
impl TaskHandle {
    pub fn state(&self) -> TaskState;        // title, turn, plan, options, commands, usage, approvals
    pub fn send(&self, text: String, images: Vec<ImageInput>) -> CoreResult<()>;
    pub fn stop(&self) -> CoreResult<()>;
    pub async fn answer(&self, ask: String, option: String) -> CoreResult<AnswerResult>;
    pub async fn set_option(&self, id: String, value: String) -> CoreResult<()>;
    pub async fn load_older(&self) -> CoreResult<bool>;
    pub fn draft(&self) -> String;
    pub fn set_draft(&self, text: String);
}
```

`TranscriptView`, `LayoutFrame` and `TextSystem` keep the shape they have in Zeron's `layout/mod.rs`, so its painter carries over: `attach`, `set_viewport`, `toggle`, `frame`, `rows_in(y0, y1)`, `display(i)`.

No panic may cross the bridge. Every failure is a `CoreError` with a sentence a person can read. Keys never appear in an error or a log.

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
- `VOUY_PUSH_URL` lets a self-hoster use another relay with their own app build. Empty turns push off.
- Ask for permission after the first task is sent, not at launch.

## 8. Screens

All follow `docs/ui-style.md`: no outlines, shadows or boxes in boxes, one accent action, Tabler icons at 1.6, Vouy as the furry render.

| Screen | What it holds |
| --- | --- |
| **Connect** | Vouy, one line of text, Scan code, Paste link, Try the demo. Scanning shows the server name first, then Connect. Google sign-in appears for a server address that offers it |
| **Tasks** | Projects as sections, tasks under them with a state mark, title and time. Waiting tasks on top. Search. New task sits where a thumb reaches. An empty page suggests a first task |
| **New task** | Message box, project, model. Can make a folder |
| **Task** | Title, transcript, message box. Plan progress above the box while it runs |
| **Approval** | A card above the message box, not a pop-up. "Allow Vouy to run this command?", the full command in mono, one button per option the engine sent |
| **Tool detail** | A sheet with the full output or diff |
| **Settings** | Servers, theme, notifications, text size, licences, version |

| Element | Value |
| --- | --- |
| Message text | Geist 16 on 24 at the default size, following Dynamic Type. Larger than the desktop's 14 on 21, for reading on a phone |
| Rows and buttons | 15. Details 13. Never under 11 |
| Message box | Radius 24. Bubble 20 with 14 by 8 padding. Cards 16 |
| Touch targets | At least 44 by 44 |
| Movement | Under 300 ms, opacity and position. None when Reduce Motion is on |
| System glass | Bars only. Never behind transcript text |

Behaviour that must be right:
- The transcript follows new text only while at the bottom. A drag upward stops it. A button returns.
- The keyboard and message box never cover the last line.
- Text already on screen never fades in again when scrolled back.
- Returning to the app shows the saved transcript at once, then catches up without a jump.
- iPad shows tasks and transcript side by side.
- Text lives in `Localizable.xcstrings`, filled from `app/assets/locales` where the words match.

Fonts: Vouy has no italic Geist faces. Take them from Zeron's `assets/fonts`, with their licence files.

## 9. Security

- Device keys live in the Keychain as `AfterFirstUnlockThisDeviceOnly`, never in SQLite, logs or backups.
- A pinned server is checked on every connection. If the certificate changes, stop and explain. There is no "connect anyway".
- A `vouy://` link opened from elsewhere always shows the server name and asks first.
- Google sign-in uses `ASWebAuthenticationSession`. The server gets `client=mobile`, which returns a one-time code, valid 60 seconds and bound to a PKCE challenge, to `vouy://auth`. The session token must not go in the redirect: another app could claim the same scheme.
- "Remove server" also tells the server to forget the device. Today only `vouy-server remove` on the server can.
- Model keys stay on the server. The app never asks for one.
- No analytics, no crash service.
- The app switcher hides the transcript when "Hide in app switcher" is on.

## 10. Phases

Each ends with a commit and its checks passing. "Linux" work needs no Mac.

| # | Work | Where | Done when |
| --- | --- | --- | --- |
| 0 | Decisions, workspace, copied crates, notices, roadmap row | Linux | Copied crates pass their own tests in the new workspace |
| 1 | Server hub, desktop sharing, org switch, mobile sign-in | Linux | Both smoke scripts pass against the container |
| 2 | `vouy-link` | Linux | A live test pairs, starts a task, drops, returns and answers an approval against a real server |
| 3 | `vouy-mobile`: items, rows, layout, themes, demo | Linux | Streaming a text gives the same rows as parsing it whole. Recorded streams match their saved results |
| 4 | Xcode project, build script, painter, demo mode | Mac | The demo opens and scrolls in the simulator. Line breaks match CoreText at 7 widths |
| 5 | Connect, Tasks, New task, Task, Settings, iPad | Mac | A UI test drives every screen in the demo, light and dark |
| 6 | Real server in the app | Mac | The live UI test passes, including airplane mode during a turn |
| 7 | Push, `VouyNotify`, relay | Mac and a phone | Approving from the Lock Screen runs the command on a real phone |
| 8 | Accessibility, speed, size, battery | Phone | Section 11 targets are met |
| 9 | CI, TestFlight, App Store text | Mac and Apple account | A TestFlight build installs and passes the release list |

Phase 1 can ship alone. Phases 2 and 3 can run side by side once the hub protocol is fixed. So can 4 and 5, once the demo core exists.

## 11. Tests and targets

```sh
cargo test --manifest-path server/Cargo.toml --locked
bun server/smoke.ts "$LINK"
bun server/smoke_hub.ts "$LINK"
cargo test --manifest-path mobile/Cargo.toml --locked
VOUY_LINK="$LINK" cargo test --manifest-path mobile/Cargo.toml -p vouy-link --test live -- --ignored
xcodebuild -project mobile/ios/Vouy.xcodeproj -scheme Vouy \
  -destination 'platform=iOS Simulator,name=iPhone 17 Pro' test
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

**CI.** `mobile.yml`: Rust tests on Ubuntu, app build and tests on a macOS runner with Xcode 26 or later. It fails if the committed UniFFI Swift is out of date. `testflight.yml`: started by hand on `main`, takes the next build number from App Store Connect, signs, uploads and waits for processing. Secrets: `AC_API_KEY_P8`, `AC_API_KEY_ID`, `AC_API_ISSUER_ID`. The relay holds the push key, not CI.

**Info.plist.** Camera (scan a code, take a photo), photos, local network ("Connect to your Vouy server on this network"), URL scheme `vouy`. No microphone and no background modes in v1. The network code is Rust, so Apple's transport rules for `URLSession` do not cover it. The pin does.

| Risk | What to do |
| --- | --- |
| AGPL and the App Store | Decision 2. Settle it before phase 9 |
| App Review needs a working app without a server | Demo mode on the first screen, plus a review server and link in the notes |
| Google sign-in may bring Apple's rule on offering another sign-in option | Keep it to a server's own organization, with links as the main way in. Ask Apple if unsure |
| Export rules: the app encrypts push text itself, beyond TLS | Answer the App Store encryption questions with that in mind |
| The hub changes a path the desktop relies on | `smoke.ts` unedited is the gate. Ship the server change on its own first |
| Server restart during a turn | The run is lost. The phone shows "Interrupted" and keeps the text. v1 does not resume it |
| Zeron's code moves on | Pinned to one commit. Take fixes by hand |

## 13. The brief to run

Copy this to the agent that will build it.

> Build the Vouy iOS app described in `docs/ios-app-plan.md`. Read the whole plan first, then `CONTRIBUTING.md`, `docs/ui-style.md`, `docs/acp-client.md`, `docs/architecture.md`, `docs/remote-engine.md`, `server/src/main.rs`, `server/src/gate.rs` and `app/src/remote_engine.rs`.
>
> Work on a new branch from the latest `main`. Clone `https://github.com/zeronsh/zeron` at `77a11caf9b253aba31788fe2d9aaa66f914e740d` outside this repository, as a read-only source. Copy only what section 5 allows and keep its MIT notice.
>
> Do phases 0 to 9 in order. After each one, run its checks, fix what fails, commit, and write one line on what was tested. Do not start a phase while an earlier check fails. Never skip, weaken or delete a test to pass. `server/smoke.ts` must pass without being edited.
>
> Rules: Swift with UIKit, no SwiftUI screens, no Swift packages. Rust decides layout and Swift paints it. The phone speaks ACP through the hub. No comments in source files. No analytics. Never log a key. Never queue an approval or guess its answer. Short plain copy with no em dashes. Colors only from the theme.
>
> If the code differs from the plan, trust the code, make the smallest sensible change and note it in the plan. Items marked **Check** need proof before you rely on them.
>
> Stop and ask only for: the choices in section 2, Apple signing or keys, publishing the server image, deploying the relay, or uploading to TestFlight. If you have no Mac, finish phases 0 to 3 and say that 4 to 9 remain.
>
> Finish with: what works, what was tested and on which device, what was not tested, and what is left.
