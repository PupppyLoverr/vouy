# Vouy for iPhone and iPad

The phone app for Vouy. The agent runs on your own server; the phone starts tasks, follows them, answers approvals and shows everything the server can do. The plan and state are in [docs/mobile-app-plan.md](../docs/mobile-app-plan.md), the server side in [docs/phone-api.md](../docs/phone-api.md), the store work in [docs/app-store.md](../docs/app-store.md).

## What is here

| Folder | What it is |
| --- | --- |
| `core/` | The Rust library `vouy_mobile`. Every screen is laid out here (`src/screens`, `src/kit.rs`), with the layout engine (`src/ui`), navigation and server calls (`src/app`), tasks and the server connection (`src/core.rs`, `src/session.rs`, `src/link.rs`) and the demo day (`src/demo.rs` and each screen group's `demo.rs`) |
| `ios/` | The Xcode project. A thin UIKit host that paints what the core sends (`Vouy/Draw`), gives it the phone's own things (`Vouy/Phone`: camera, photos, speech, voice, Face ID, notifications, Live Activity), widgets and Control Center buttons (`Widgets`), and the notification extension that opens sealed alerts (`Notify`) |
| `assets/pictures/` | Crew, hats, waves, backgrounds and the demo pictures, built into the app |
| `preview/` | Draws any screen in Chromium on Linux and compares it with its design |
| `relay/` | The push relay: it signs sealed alerts with Apple's key and forwards them. See its README |
| `licenses.ts` | Lists every crate built into the app with its licence, and checks that each one fits |

Fonts come from `app/assets/fonts` (Geist and Geist Mono) and icons from `app/assets/icons` and `core/icons`; `core/build.rs` and `core/src/ui/text.rs` build them in.

## Build and test on Linux

```sh
cd mobile/core
cargo test --lib --locked
cargo clippy --all-targets --locked -- -D warnings
cargo test --test walk
```

`walk` opens every screen at a small phone size, in light and on an iPad, and presses everything it can. `buttons`, `wired`, `mirror`, `safety`, `settings` and `contract` run with plain `cargo test` too: every control does something, the phone is told what is drawn, nothing private leaks, the main settings kept on the phone have an effect, and every op the app sends is in the contract and answered by the server.

Look at screens without a Mac (needs Chromium through Node, and the design pictures for the compare step):

```sh
DESIGNS=/path/to/designs mobile/preview/look.sh XTasks XTask
DESIGNS=/path/to/designs mobile/preview/look.sh all
```

It prints the share of pixels that differ from each design and writes `XName-compare.png` (design, app, difference). `XName+Words` presses the button named Words first; `XName@1194x834` sets another size.

Against a real server, with the engine built:

```sh
cd server && cargo build --locked
VOUY_ENGINE=/path/to/vouy ./smoke_phone.sh            # every phone area, or name some: files git
cd ../mobile/core && VOUY_ENGINE=/path/to/vouy cargo test --test every_screen
```

`every_screen` starts `server/target/debug/vouy-server` with a fake model and walks every screen on it. It also needs `python3` and `git`, and skips with a message when one of them, the server or the engine is missing. `tests/live.rs` holds ignored checks of reconnecting, two servers, a changed certificate and approvals answered elsewhere; run them by hand with `VOUY_LIVE_LINK` (and `VOUY_LIVE_LINK_TWO`) set to fresh links, `VOUY_LIVE_BOUNCE` to a command that restarts the server, and `cargo test --test live -- --ignored`.

## Build on a Mac

You need Xcode 26 or later and Rust with the iOS targets:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
open mobile/ios/Vouy.xcodeproj
```

The project's first build phase runs `scripts/ios/build-core.sh`, which builds the core for the phone or the simulator and makes the Swift bindings in `mobile/ios/Core/` (not in git). Pick your team under Signing for the Vouy, VouyWidgets and VouyNotify targets to run it on a phone.

From the command line (CI does the same with a Release build, on a simulator picked by `scripts/ios/pick-sim.py`):

```sh
scripts/ios/build-core.sh iphonesimulator
xcodebuild build-for-testing -project mobile/ios/Vouy.xcodeproj -scheme Vouy \
  -destination 'platform=iOS Simulator,name=iPhone 17' CODE_SIGNING_ALLOWED=NO
```

The `Shots` UI test opens each screen named in `scripts/ios/screens.txt` and saves a picture. The app takes `-screen XTasks` at launch to open the same state the previewer draws.

CI (`.github/workflows/mobile.yml`) runs the core's unit tests and clippy on Ubuntu, then on macOS builds for the simulator, takes the screenshots, reports app size and start time, and builds for a real phone without signing. Nothing is signed or uploaded yet.

## Connect a phone

1. On the server, make a link: `vouy-server link` (with Docker: `docker compose exec vouy vouy-server link`), or press the link button in `/admin`. It looks like `vouy://host:7332/?code=...&pin=...`, works once and for one hour.
2. On the phone, open Vouy, tap **Scan the code** and point it at the code: the desktop shows one in Settings, General, Your servers under **Pair mobile app**, `/admin` shows one under **Connect link**, and the terminal draws one once `VOUY_HOST` is set. Or tap **Paste a link instead** and paste the link.
3. The phone shows the server's name and the AI provider your words go to. Confirm, and it pairs: the server gives the phone its own key, which stays in the Keychain.

The pin is the hash of the server's certificate; the phone accepts only that certificate. Behind a proxy with a real certificate the link has no pin.

Without a server, tap **Look around first** on the start screen. The app opens with an example day and answers every screen from built-in data.

## Notifications

The server seals each alert for one phone and posts it to a push relay, which signs it for Apple. Set `VOUY_PUSH_RELAY=https://your-relay` on the server; without it the server says notifications are off. The relay needs the App Store owner's Apple push key. See [relay/README.md](relay/README.md).

## Left to do

- Run on real phones and send to TestFlight. Both need the Apple developer account and signing.
- Host the push relay with Apple's key.
- Settle the licence for the App Store build.
- See the table in section 10 of the plan for the rest.
