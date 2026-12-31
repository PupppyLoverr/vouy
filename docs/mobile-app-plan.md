# Vouy mobile: design and build plan

Goal: a new native Vouy app for iPhone and iPad, then Android, in its own new folder, `mobile/`. You can start tasks, watch them, answer approvals, steer and stop, while the agent runs on your own server. It uses the stack Zeron uses for its own apps.

- **Design:** [mockups](https://claude.ai/artifact/ScvNScN4kAfcNimGamPp1h) (private until shared). Pictures are in section 8.
- **Stores:** section 14 covers the App Store, section 15 Android and everything else.
- **Nothing is reused from the old mobile app.** It was removed in `f0627f67`.

Read against `vouy` main `64926b5a` (v0.1.51) and `zeronsh/zeron` `77a11caf`. Everything stated about either comes from reading code at those commits. Nothing here has been built or run yet. Points that still need proof are marked **Check**.

To build it, settle section 2, then give an agent the brief in section 13. Phases 0 to 3 need no Mac.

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
| 4 | Apple and Google accounts, app name, bundle ID | `uy.vo.mobile` on both. The desktop app is `uy.vo.app`. Use organization accounts if Vouy has a company | Signing, and Play's testing rule (section 15) |
| 5 | The server change in section 4 | Do it first, in its own pull request | The phone cannot work well without it |

## 3. Scope

**In v1**
- Connect by QR code or pasted link. Several servers.
- A clear screen, before anything is sent, that names the AI provider and asks for agreement.
- Report a reply, from inside the app.
- Task list by project, search, new task, new project folder.
- Live transcript: markdown, code, thinking, tools, diffs, plan, notices, errors.
- Message box: send, steer, stop, images, slash commands, model and mode.
- Approvals in the app and from the Lock Screen.
- Push for: needs approval, finished, failed.
- Offline reading of tasks already opened. All 11 Vouy themes, skies and glass settings. iPad split view.
- A demo mode, for people without a server, for UI tests and as a help to App Review.

**Next, after the iPhone release:** Android (section 15).

**Later:** Google sign-in, voice, terminals (the server has no terminal action), file browser and Review, Tides, Crew, Glide, and connecting to a desktop with no server.

Google sign-in waits on purpose. Without it there are no accounts in the app, so Apple's rules on sign-in options and account deletion do not come into play. Dictation comes from the system keyboard, so there is no microphone button.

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
  android/                   Kotlin and Compose on the same core (section 15)
  relay/                     push and reports
scripts/ios/build-core.sh
scripts/android/build-core.sh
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
- Reports go to the same relay at `/report`, and on to a mailbox. The app shows the exact text before sending. This is the only case where the relay receives readable text.
- `VOUY_PUSH_URL` lets a self-hoster use another relay with their own app build. Empty turns push off.
- Ask for permission after the first task is sent, not at launch.

## 8. Screens

Clear glass controls float over a Vouy sky. Everything you read stays flat. The type, colors, icons, copy and furry Vouy follow `docs/ui-style.md`. The one exception to its rule on outlines and shadows is the thin rim and soft shadow that system glass draws for itself.

![Welcome, confirm server, home and menu](images/mobile/start.webp)
![New task, task running, approval and changes](images/mobile/task.webp)
![Crew, More, Look and Lock Screen](images/mobile/crew.webp)
![Light home, light task and Android](images/mobile/more.webp)
![iPad](images/mobile/ipad.webp)

**Where it comes from**
- **Vouy desktop:** the sky with characters, the headline, Vouy sitting on the message box, the crew, the themes.
- **Zeron:** round glass buttons, joined glass buttons at the top right, a glass message box with a status pill above it, flat rows with a small project line and a colored state, filter chips, a sky that is softened behind transcripts.
- **Vouy's old Lynx app:** the floating Home, Crew and More bar, the slide-out menu, the two-column More page.
- **LUNA, Lynx's design language:** stacked surfaces, thin see-through fills on controls, big round corners, and a hint of its rose and lavender in the light. Its values were read from the `lynx-ui` repository. This changes the look only. The app is still Swift with UIKit.

**Glass rules**
1. Use the system material: `UIGlassEffect(style: .regular)`, interactive on buttons. Never paint a fake one on iOS. Check the exact calls against the iOS 26 SDK.
2. Glass is for things that float: top buttons, message box, status pill, tab bar, menu, sheets, approval card.
3. Rows, bubbles, code, diffs and tiles are flat fills. Never glass inside glass: controls inside a glass panel use a plain see-through fill.
4. Put neighbouring glass buttons in one `UIGlassContainerEffect`, so they join and the phone draws them once.
5. One solid button per screen. It is the main action.
6. The strong sky is for Welcome, Home, New task and Crew. Task, Changes, More and Look use the softened one, so text stays easy to read.
7. When Reduce Transparency is on, or Glass is set to Off, every glass surface becomes the theme's solid menu color. Tinted adds the theme's background to the glass.
8. All text keeps 4.5 to 1 contrast over the brightest part of the sky, in all 11 themes. Test it with screenshots.
9. Android draws the same shapes in solid theme colors, with no blur.

The mockup sky was drawn to match, so use the desktop's own shader or artwork in the app. The mockup glass is a web approximation. Real iOS glass also bends the light at its edges.

| Screen | What it holds |
| --- | --- |
| **Welcome** | Vouy waving, one line of text, Scan code, Paste a link, Try the demo |
| **Confirm server** | Server name and address, what the pin protects, which AI provider gets your messages, **Agree and connect** or **Not now**. Nothing is sent to a model before Agree. It returns if the provider changes. Not now makes the server forget the phone |
| **Home** | Menu, server button, headline, Vouy sitting on the message box. Filters: All, Needs you, Working, Done. Tasks with project, title, last step and state, waiting ones first. Tab bar. An empty page suggests a first task |
| **Menu** | Search, Home, Crew, Needs you, then projects with their tasks. On iPad it is the sidebar |
| **New task** | Message box with project, model and permission mode, over the sky. The project list opens as a glass menu and can make a folder |
| **Task** | Title and project, Changes and More, transcript, a pill with the current plan step, message box. Steer while it runs, with Stop beside it |
| **Approval** | A glass card in place of the message box, not a pop-up. "Allow Vouy to run this?", the full command, one button per option the engine sent |
| **Changes** | A sheet with each file, its counts and its diff. Commit and "Ask for a change" send a prompt, so the phone never touches files itself |
| **Tool detail** | A sheet with the full output |
| **Reply menu** | Copy, share, **Report this reply** |
| **Crew** | The six teammates and what each does, a few first questions, a message box. Later, see below |
| **More** | Projects, servers, look, notifications, privacy and AI providers, security (Face ID for approvals, app switcher), support, about and licences, search. Delete everything on this phone is under Security |
| **Look** | Live preview, sky, glass (Clear, Tinted, Off), all 11 themes, light and dark |
| **Lock Screen** | The task, the exact command, Allow once, Deny, Open Vouy. iOS draws the notification and its buttons, so their look is only a guide |

**Crew waits.** No Crew support was found in the server, only in the desktop app. Until the server has it, v1 leaves out the Crew tab and menu row, and the bar has Home and More. Do not ship an empty tab.

Not drawn yet: search, the empty home, connection lost, tool detail, the reply menu and Android's other screens. They follow the same parts. Draw them before phase 5.

| Element | Value |
| --- | --- |
| Message text | Geist 16 on 24 at the default size, following Dynamic Type. Larger than the desktop's 14 on 21, for reading on a phone |
| Rows and buttons | 15. Details 13. Never under 11 |
| Message box | Glass, radius 26, or 28 with a second row. Controls inside 38 high. Bubble 20 with 14 by 8 padding. Cards 16 |
| Touch targets | At least 44 by 44 |
| Glass buttons and tab bar | 46 round. Bar 58 high with fully round ends, 28 from the sides |
| Sheets and approval card | Radius 38, 10 from the screen edge |
| Movement | Under 300 ms, opacity and position. None when Reduce Motion is on |
| Glass | Floating controls only, by the rules above |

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
- "Remove server" also tells the server to forget the device. Today only `vouy-server remove` on the server can.
- "Require Face ID to approve" also covers approvals from the Lock Screen: the system asks for the unlock there.
- Model keys stay on the server. The app never asks for one.
- No analytics, no crash service.
- The app switcher hides the transcript when "Hide in app switcher" is on.

## 10. Phases

Each ends with a commit and its checks passing. "Linux" work needs no Mac.

| # | Work | Where | Done when |
| --- | --- | --- | --- |
| 0 | Decisions, workspace, copied crates, notices, roadmap row | Linux | Copied crates pass their own tests in the new workspace |
| 1 | Server hub, desktop sharing, org switch, name and provider, reusable review code | Linux | Both smoke scripts pass against the container |
| 2 | `vouy-link` | Linux | A live test pairs, starts a task, drops, returns and answers an approval against a real server |
| 3 | `vouy-mobile`: items, rows, layout, themes, demo | Linux | Streaming a text gives the same rows as parsing it whole. Recorded streams match their saved results |
| 4 | Xcode project, build script, painter, demo mode | Mac | The demo opens and scrolls in the simulator. Line breaks match CoreText at 7 widths |
| 5 | Connect, Tasks, New task, Task, Settings, iPad | Mac | A UI test drives every screen in the demo, light and dark, and with Reduce Transparency on |
| 6 | Real server in the app | Mac | The live UI test passes, including airplane mode during a turn |
| 7 | Push, `VouyNotify`, relay, reports | Mac and a phone | Approving from the Lock Screen runs the command on a real phone |
| 8 | Accessibility, speed, size, battery | Phone | Section 11 targets are met |
| 9 | CI, TestFlight, then the store list in section 14 | Mac and Apple account | A TestFlight build passes the release list, then every row in section 14 is ticked |
| 10 | Android app and Play release | Linux and an Android phone | Section 15 is met |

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
| App Review rejects the app | Section 14. The likeliest reasons are a reviewer who cannot get in, and reading the app as a remote desktop or thin client |
| The hub changes a path the desktop relies on | `smoke.ts` unedited is the gate. Ship the server change on its own first |
| Server restart during a turn | The run is lost. The phone shows "Interrupted" and keeps the text. v1 does not resume it |
| Zeron's code moves on | Pinned to one commit. Take fixes by hand |

## 13. The brief to run

Copy this to the agent that will build it.

> Build the Vouy mobile app described in `docs/mobile-app-plan.md`, in the new folder `mobile/`. Match the pictures in section 8. Read the whole plan first, then `CONTRIBUTING.md`, `docs/ui-style.md`, `docs/acp-client.md`, `docs/architecture.md`, `docs/remote-engine.md`, `server/src/main.rs`, `server/src/gate.rs` and `app/src/remote_engine.rs`.
>
> Work on a new branch from the latest `main`. Clone `https://github.com/zeronsh/zeron` at `77a11caf9b253aba31788fe2d9aaa66f914e740d` outside this repository, as a read-only source. Copy only what section 5 allows and keep its MIT notice.
>
> Do phases 0 to 9 in order. Leave phase 10, Android, until the iPhone app is in TestFlight. After each one, run its checks, fix what fails, commit, and write one line on what was tested. Do not start a phase while an earlier check fails. Never skip, weaken or delete a test to pass. `server/smoke.ts` must pass without being edited.
>
> Rules: Swift with UIKit, no SwiftUI screens, no Swift packages. Rust decides layout and Swift paints it. The phone speaks ACP through the hub. No comments in source files. No analytics. Never log a key. Never queue an approval or guess its answer. Short plain copy with no em dashes. Colors only from the theme. Glass only by the rules in section 8.
>
> If the code differs from the plan, trust the code, make the smallest sensible change and note it in the plan. Items marked **Check** need proof before you rely on them.
>
> Stop and ask only for: the choices in section 2, Apple signing or keys, publishing the server image, deploying the relay, uploading to TestFlight, or submitting to a store. If you have no Mac, finish phases 0 to 3 and say that 4 to 9 remain.
>
> Finish with: what works, what was tested and on which device, what was not tested, and what is left.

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

**Stack.** Kotlin and Jetpack Compose over the same `vouy-mobile` library through UniFFI's Kotlin output, as Zeron does. Server client, storage, transcript layout, themes and demo are shared. Screens, painting, gestures, key storage and push are written for Android. That is why sections 4 and 6 must stay free of Apple-only ideas: `KeyVault`, `PushTarget` and `TextSystem` are the only places where the platforms differ.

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
| [Testing](https://support.google.com/googleplay/android-developer/answer/14151465): personal accounts made after 13 November 2023 need 12 testers opted in for 14 days in a row before release | Use an organization account if there is one. Otherwise start the closed test as soon as phase 10 has a usable build |
| [AI content](https://support.google.com/googleplay/android-developer/answer/13985936): people must be able to report offensive output without leaving the app | The same Report this reply |
| Data safety form, privacy policy, access for reviewers | Same facts and review server as for Apple |

The Google rules come from search summaries of those pages, because the pages could not be opened from where this was written. Read them before submitting.

**Done when:** the shared core's tests pass on Android, a UI test drives every screen in the demo, a live test approves a command from a locked phone, and the app passes Play's pre-launch report.
