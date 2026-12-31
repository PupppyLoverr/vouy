# Vouy on the App Store

What to enter in App Store Connect, what to tell App Review, the risks, and what only the owner can do. It describes the app as it is in `mobile/`. Items marked **Owner** are decisions or facts this repository cannot settle. Read Apple's [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/) and the App Store Connect forms again on the day you submit: their wording changes.

## App information

| Field | Value |
| --- | --- |
| Name | Vouy. **Owner**: check that the name is free in App Store Connect |
| Subtitle (30 characters at most) | Your AI agent, on your server |
| Bundle ID | `uy.vo.mobile`. Extensions: `uy.vo.mobile.widgets`, `uy.vo.mobile.notify` |
| SKU | **Owner**, any text, for example `vouy-ios` |
| Primary category | Developer Tools |
| Secondary category | Productivity |
| Price | Free. No in-app purchases |
| Copyright | 2026 Woozlit (from `LICENSES/NOTICE.txt`). **Owner**: confirm the legal name |
| Support URL | ______________________ (**Owner**) |
| Marketing URL | ______________________ (**Owner**, optional) |
| Privacy policy URL | ______________________ (**Owner**, required) |
| Contact for review | name ________ phone ________ email ________ (**Owner**) |

**Keywords** (100 characters at most, commas without spaces):

```
ai,agent,coding,code,self-hosted,server,tasks,terminal,git,developer,approvals,assistant
```

**Promotional text** (can change without review):

```
Start a task from your phone, watch it run on your own computer, and approve commands from the Lock Screen.
```

**Description:**

```
Vouy is an AI agent that works on your own computer or server. This app lets you use it from your iPhone and iPad.

Start tasks, follow each step as it happens, and answer when Vouy asks before it runs a command. Approve from the Lock Screen, or open the task and steer it.

Your projects, chats and model keys stay on your server. The app connects only to servers you pair it with, and it shows which AI provider your words go to before you send anything. There are no accounts, no ads and no tracking.

What you can do:
- Start, follow, steer and stop tasks, with plans, steps and changes
- Answer approvals and questions, on the Lock Screen too
- Browse files, review changes, commit and manage branches
- Talk to Vouy by voice, or dictate
- Open sheets, documents, whiteboards, designs and 3D models from your projects
- Crew teammates, scheduled tasks and several models working on one goal
- Widgets, a Live Activity and Control Center buttons
- Light and dark, iPhone and iPad

You need Vouy running on a computer or server you own. Without one, tap Look around first to try the app with an example day.
```

Do not call the app a remote desktop, a screen sharing app or a thin client anywhere in the store text.

## Screenshots

Take them from the real app, not the design pictures. The `Shots` UI test in CI saves every screen named in `scripts/ios/screens.txt`, opened in the demo day. App Store Connect asks for the largest iPhone and iPad sizes; take those on the matching simulators (for example iPhone 17 Pro Max and iPad Pro 13 inch) with `TEST_RUNNER_SCREENS` set to the screens you want.

## Age rating

Answer the questionnaire as the app is. Suggested answers:

| Question | Answer | Why |
| --- | --- | --- |
| Violence, sexual content, horror, profanity, drugs, gambling and the other content descriptions | None | The app shows no such content of its own |
| Unrestricted web access | Yes | The browser screen opens any address the user types, loaded through their server |
| User-generated content, messaging between users | No | People do not see each other's content. In a team on one server, members see only their own tasks |
| AI chatbot or assistant | Yes, if the form asks | Replies are written by the AI model the server uses |
| Advertising, contests, medical or health information | No | |

The rating follows from these answers; unrestricted web access usually gives the highest one. **Owner**: confirm the answers and the result.

## App privacy

Suggested answer: **Data Not Collected**. This holds only if the facts below stay true. Apple counts data as collected when it leaves the device and the developer or a partner can keep it longer than it takes to answer the request.

- Chats, files, pictures, voice text and model keys go only to the server the user paired. That server belongs to the user, not to the developer. A model key typed in Settings, AI accounts is sent to that server and not kept on the phone. Signing in to a model provider opens that provider's page in the browser.
- Speech is turned into text by Apple's speech recognizer, on the device when the device can do it.
- Push: the user's server seals each alert so only this phone can read it, then posts it to the push relay (`mobile/relay`). The relay sees the phone's push token, the app's bundle ID, the sealed bytes, the server's IP address, and the visible fallback text: the title "Vouy" with one line that names the kind of alert ("Vouy needs you", "A task failed", "A task is done", "A tide ran"), plus the sound choice and whether Allow and Don't allow buttons are offered. It forwards them to Apple and keeps nothing; it prints only the kind of message and Apple's answer. **Owner**: run the relay and the HTTPS proxy in front of it without access logs, or with logs kept briefly and only for abuse limits, and say so in the privacy policy. If logs keep IP addresses or tokens longer, declare them.
- "Report a problem" and "Help" open GitHub in the browser. "Report this reply" (see below) opens Mail or the issue page with a report the person has read first. Nothing is sent from the app itself.
- No analytics, no crash reporting, no advertising IDs, no tracking (`NSPrivacyTracking` is false).

The privacy manifests (`PrivacyInfo.xcprivacy`) declare no collected data and these required-reason APIs:

| Target | API | Reason | Used for |
| --- | --- | --- | --- |
| Vouy | File timestamps | C617.1 | The core reads file dates and sizes in its own folders: removing the oldest saved tasks, attachment sizes |
| Vouy | User defaults | CA92.1 | The launch argument `-screen` that opens one screen for screenshots, and which of the phone's voices each Vouy voice uses |
| Vouy | System boot time | 35F9.1 | Measuring time between events (start time, animations) |
| VouyWidgets, VouyNotify | File timestamps | C617.1 | The shared board file in the app group, which the widgets read and VouyNotify writes. Kept so a file call in a later change is covered |

The app reads no disk space and uses no other required-reason API. Check again whenever a new API or library is added.

## Export compliance

The app uses standard encryption only: TLS through rustls and ring for every server connection, and X25519 with AES-GCM to open sealed notifications. Nothing is proprietary. Vouy's source is public.

`Info.plist` sets `ITSAppUsesNonExemptEncryption` to false, which tells Apple the app needs no export documents. In App Store Connect the questions are roughly: does the app use encryption (yes), proprietary or non-standard algorithms (no), standard algorithms instead of or besides Apple's (yes, because rustls and ring are not Apple's), and whether it ships in France. **Owner**: confirm this classification before the first upload, with advice if unsure. If the answers lead to documents, set the key to true and upload them.

## Notes for App Review

Paste and adapt:

```
Vouy is the phone app for an AI agent that runs on a computer or server the user owns. The app is a full native interface with its own saved data. It is not a remote desktop: a tap on the phone is never sent to the screen of a computer.

Two screens show pictures of something that runs on the person's server. The simulator screen, for people who make apps, shows an iPhone or Android simulator and passes taps on to that simulator only. The other is in a voice call. During a voice call the person can let the agent look at the computer that runs their own server. The phone then shows the picture the agent sees, about one a second. The agent can click and type there only after the person taps "Only looking. Tap to let it click.", and stops when they tap it again or hang up. The computer is the person's own, and only its owner or an admin of their team can use this.

To try it without a server: on the first screen tap "Look around first". The app opens with an example day built into the app. Every screen works there with sample data: open a task, approve a command when asked, look at changes and files, start a voice chat.

To try it with a server: [Owner: a review server address, or a QR code image attached to this submission, that works more than once until review ends]. Paste the link after "Paste a link instead". Start a task such as "Run the tests" in the sample project, then approve the command when asked.

All code runs on the user's server. The app downloads no code. The browser screen shows web pages with WebKit, loaded through the user's server.

There are no accounts, purchases or ads. Settings, About, "Terms and privacy" explains where data goes and has "Delete my data". Settings, Privacy and security, "Delete everything from this phone" also offers "My data on <server>", which deletes the person's data from that server after asking twice. A team member leaves a team from Settings, Team, by tapping their own name. Holding any AI reply in a task or in the crew chat shows "Report this reply". "Report a problem" opens our issue page.

Notifications need the user's server to be set up for them, so they cannot be tried in the example day.
```

The example day is the app's demo mode (`src/demo.rs` and each screen group's `demo.rs` in `mobile/core`). It answers every server request from built-in data, and the main changes stick while the app runs. Guideline 2.1 asks for a working way in; a demo mode may need Apple's approval, so a review server is the safer main way in. **Owner**: decide whether to host one: it needs a sample project, a spending cap on the model key and nothing private, and someone watching it until review ends.

## Risks and what the app does

| Risk | What the app does | Left for the owner |
| --- | --- | --- |
| **AGPL and the App Store.** The AGPL is widely read as clashing with Apple's terms of use. A contributor could ask Apple to take the app down | Nothing in the app can fix this | **Owner**: decide the licence of `mobile/` for the store build (for example AGPL with an App Store exception, or a separate licence), get consent from contributors whose code is in `mobile/`, and get legal advice. The app now says AGPL (see below), so change that text if the licence changes |
| **Running code from a server (2.5.2).** Apps may not download code that changes their features | All screens are built into the app. The server sends data: text, pictures, diffs, lists. Agent commands and extensions run on the server, never on the phone. There are no remote switches that turn features on | Keep it that way: no scripts or screens loaded from the server |
| **Remote desktop or thin client (4.2.7, 4.2).** Apps that stream another computer's screen have strict limits | The app draws its own native screens from data and keeps its own offline copy. The browser renders pages on the phone with WebKit through the user's server. Two screens show pictures of something running on the server. The simulator screen shows an iPhone or Android simulator and passes taps, swipes and typing on to it. The call screen where Vouy looks at the computer shows that computer's own screen, about one picture a second; the person's taps are not sent to it, and the agent clicks only after they allow it | **Owner**: decide whether to keep both in the store build. The review notes above explain both; take out the lines of one that goes |
| **A browser inside the app (2.5.6).** Web browsing must use WebKit | It uses `WKWebView`. `NSAllowsArbitraryLoadsInWebContent` is on so pages from the user's own network over plain http load | None |
| **Account deletion (5.1.1(v)).** Apps that let people create an account must let them delete it in the app | There is no sign-up in the app: a phone pairs with a server by a link from its owner. "Delete my data" removes everything the app keeps on the phone, and "Remove" on a server also tells that server to forget the phone (`machine.leave`). Settings, Privacy and security, "Delete everything from this phone", "My data on <server>" deletes the person's tasks, crew, profile, pet setting and notification sign-ups from the server (`team.forget`), after two questions; on the server's own phone it also deletes the server's memories and says that files in the work folder stay. On a server with a team, an admin can invite members (`team.invite`) and remove them (`team.remove`), and a member can leave by tapping their own name in Settings, Team (`team.leave`). The last admin must make someone else an admin first. A smoke check (`server/smoke_team.ts`) proves that after `team.forget` nothing of that person is left in the server's data folder and nothing of another member changed | **Owner**: Apple may count a team invite as making an account. Leaving and deleting now both work in the app |
| **AI content (1.2, 5.1.2(i)).** Apps with AI output need a way to report it, and must say where personal data goes before sharing it with an AI service | The pairing screen (XConfirm) names every AI company the server uses before the first prompt, and the person agrees with "Agree and connect". When they later pick a model, or a default model, from a company they were not told about, the app asks "Send your words to <company>?" first and remembers the answer for that server. Holding a reply in a task or in the crew chat shows "Report this reply": three plain reasons, a line to write, and a switch to add the reply's words. The sheet shows the exact report before anything leaves; sending opens Mail (when an address is set) or the GitHub issue page with the report filled in. Nothing is sent by itself | **Owner**: fill in the report address in `MAIL` in `mobile/core/src/screens/settings/report.rs` (empty now, so only the issue page is offered), and read the reports |
| **Background audio (2.5.4)** | `UIBackgroundModes` holds only `audio`, used during voice calls | Make sure audio stops when a call ends |
| **Push needed to work (4.5.4)** | Everything works without notifications. Permission is asked only when the person taps Allow notifications in Settings, never at launch. There are no marketing alerts | None |

## What the owner must do

1. **Apple developer account.** An organization account if Vouy has a company (needs a D-U-N-S number). Fill in the trader status for the EU and the other account forms.
2. **Identifiers.** Register `uy.vo.mobile`, `uy.vo.mobile.widgets` and `uy.vo.mobile.notify`, the app group `group.uy.vo.mobile`, and the Push Notifications capability for the app.
3. **Signing.** Set the team (`DEVELOPMENT_TEAM`) for the Vouy, VouyWidgets and VouyNotify targets; the project leaves it empty. Automatic signing works. `Vouy.entitlements` says `aps-environment` development; Xcode writes production when it exports for the App Store or TestFlight. Release builds tell the server to use Apple's production push service, so a Release build run straight from Xcode on a phone gets no alerts; use Debug for that.
4. **Push key and relay.** Make an APNs key (.p8) in the developer account, host `mobile/relay` behind HTTPS with that key (see `mobile/relay/README.md`), and set `VOUY_PUSH_RELAY` on servers. Decide who pays for and watches the relay.
5. **Upload.** There is no TestFlight workflow yet. Either archive and upload from Xcode, or add a workflow with an App Store Connect API key kept in GitHub secrets.
6. **Licence decision** (see Risks). The app says AGPL now; change the text if the licence changes.
7. **Pictures.** Confirm that the backgrounds (`wall-*`), demo pictures (`demo-*`) and the simulator picture (`mobile/core/src/screens/code/sim.jpg`) are Vouy's own or free to ship. See `app/assets/licenses/phone.txt`.
8. **Pages.** Put the privacy policy and support pages online, and fill in the blanks above.
9. **Before each submission:** test the exact build on a clean phone and on IPv6-only Wi-Fi, keep the review server up until the answer comes, and release in stages: internal TestFlight, external TestFlight, then a phased release.

## Versions and build numbers

- `MARKETING_VERSION` (shown as the version, for example 0.1.0) and `CURRENT_PROJECT_VERSION` (the build number) are set per target in `project.pbxproj`. The app and both extensions must have the same values, or the upload is refused.
- Every upload needs a build number higher than the last one for that version. A new version can start again at 1.
- The About screen shows the core's version from `mobile/core/Cargo.toml`. Raise it together with `MARKETING_VERSION`.
- Uploads must be built with Xcode 26 or later and the iOS 26 SDK. The lowest iOS version is 26.0.

## Licences shown in the app

Settings, About, "Open source licences" says that Vouy is under the AGPL and lists everything the app ships, each with its full licence text: Vouy, the fonts, the icon sets and every crate. `mobile/core/build.rs` packs the texts from `LICENSE` and `app/assets/licenses`. Run `bun mobile/licenses.ts --check` to check the crates and `--write` to make the crate list again after `Cargo.lock` changes. Every crate fits; the uniffi crates are MPL-2.0, which asks to say where their source is.
