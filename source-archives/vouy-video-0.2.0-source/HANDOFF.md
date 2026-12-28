# Handoff prompt: V-O-U-Y VIDEO

Paste everything below to the next agent, and give it the source zip (or the git bundle).

---

You are taking over V-O-U-Y VIDEO, a free, open source, AI-native desktop video editor written in Rust with GPUI. Version 0.2.0 is built, packaged and delivered. Your job is what is left.

## Where the code is

- Repository `mohameodo/vouy` on GitHub. All of the app is in the folder `VOUY-Video/`. The only file outside it is `.github/workflows/vouy-video.yml`. The licence is `LICENSE` (AGPL-3.0-or-later).
- Branch `claude/gifted-hawking-awlps0`, tip `f8204a8`, 38 commits ahead of `cb8a152` on `main`. **It is not on GitHub**: every push was refused with 403 because the Claude GitHub App had no access to the repository.
- To restore with history, from a clone of the repository:

```bash
git fetch /path/to/vouy-video-backup-0.2.0-final.bundle claude/gifted-hawking-awlps0:claude/gifted-hawking-awlps0
```

```bash
git push -u origin claude/gifted-hawking-awlps0
```

- The source zip holds the same files without history. Do not open a pull request unless the owner asks.

## First jobs

1. Push the branch, once access works.
2. Run the CI workflow. It has never run, so treat its Windows and macOS jobs as untested.
3. Ask the owner to try the Windows installer on a real Windows computer. It was only run under Wine, with stand-ins for the parts of Windows that Wine lacks.

## What the owner asked for (keep to it)

- A modern, minimalist, polished, very convenient editor that looks made by a person.
- AI that can make film-grade long videos of almost any kind. Human and AI each get full control, whoever is given it. Any agent works through MCP; the built-in AI uses the owner's own key.
- As good as or better than Palmier Pro, motionfly and the other AI editors; lightweight and fast; app under 50 MB.
- External MCP servers and services such as Higgsfield, ElevenLabs and Fish Audio.
- Short progress updates during long work.
- macOS is skipped for now. The Woozlit model (repository `mohameodo/woozlit-webui`) is parked: "leave the model for later".

## Rules that stay

- Never claim something was tried that was not. Say plainly what is not done.
- Never call a paid model service in tests; use the local stand-in in `crates/vv-connect/tests/standin/`. Spending or sending anything needs the person's yes.
- Only licensed, public-domain or original material. Port no code from Palmier Pro.
- Do not change the existing Vouy app outside this folder.
- `docs/design.md` decides questions of design. `tests/design_rules.rs` in `vv-desktop` holds the window to it.
- Style: few comments, short plain sentences, sentence case, British spelling, no em dashes, no marketing, no telemetry, no rustfmt.

## Build and test

```bash
cd VOUY-Video
scripts/build-ffmpeg.sh
cargo test --workspace --no-fail-fast
```

```bash
scripts/package-linux.sh
```

```bash
scripts/package-windows.sh
```

Rust 1.98 or newer. `docs/building.md` lists the system packages. A full build needs a good deal of disk and time: on 4 cores the Linux packages took about 10 minutes with most parts already built.

## State at handover (25 December 2026)

- Tests: 1,561 below the window and 882 in the window passed, none failed, 25 ignored.
- Linux packages: install, run and removal tested. The AppImage opened a film, played it and exported it in 1080p with sound. They need glibc 2.39 (Ubuntu 24.04 or newer).
- Sizes: AppImage 49.3 MB (the limit is 50), Windows installer 40.5 MB. Unpacked: 102 MB Linux, 91 MB Windows.
- `docs/testing.md`, "Last run", still shows older numbers. Update it.

## Open work

**Never tried**
- Windows or macOS on real computers; a real graphics card, sound card or screen reader.
- Any real AI service, Claude Code or Codex as the agent, or any paid provider. Their adapters were written from public documentation.
- Listening to the sound by ear.
- The 60-minute steadiness run on the final build (`scripts/steadiness.py`).
- Speed measurements of the final build.

**Missing next to the best editors**
- Lip-synced dubbing, removing objects, eye contact.
- Search of footage by what the picture shows.
- Telling speakers apart, screen recording, direct upload, work together on one project, OFX and VST plug-ins.
- Drawing on the graphics card: everything is calculated on the processor.
- Further film finishing was planned and waits for the owner to choose.

**Small things**
- The tool list for agents is 92,996 characters; the limit in `surface.rs` is 93,000. Shorten or join descriptions before adding to it.
- After a cut and its undo the top bar still says "Not saved".
- Two compiler warnings: `decode` in `vv-audio/src/testing.rs`, and a renamed gpui method in `vv-desk-colour/src/colour/near.rs`.
- Library previews all show the same dark first frame.
- Windows files are not signed.

`docs/roadmap.md` has the full list of known limits, including the weak spots of the film recipes and the built-in rules.
