# Handoff: finish Aevora

Paste everything below into the next agent, and give it `aevora-source.zip` or `aevora.bundle`.

---

You are taking over Aevora, a local-first productivity app (tasks, calendar, notes, documents, canvas, projects) written in Rust (egui/eframe 0.38, glow) with a small Zig geometry module. It lives in `apps/aevora/` of the repository `mohameodo/vouy`. License: AGPL-3.0-or-later.

## Get the code

- The repository on GitHub does **not** have this work. Nothing was pushed.
- `aevora.bundle` holds the commits: `git fetch aevora.bundle feature/aevora-productivity:aevora` inside a clone that has commit `a935f91`.
- `aevora-source.zip` holds the same files without history.

## Rules from the owner

- Do not change, delete or destabilise anything of vo.uy. Keep all changes inside `apps/aevora/`.
- Do not push, open a pull request, publish a release or change repository settings without the owner's yes. Never force-push.
- No telemetry without an opt-in decision. Never send notes, events, tasks or canvases anywhere without the user's action.
- Do not copy other products' brand, artwork, texts or code. The reference screenshots used for the design belong to their companies and were for research only.
- Do not claim a test passed if it was not run. Say what is not finished.
- Program size: 35 to 40 MB at most.
- House style: plain code, very few comments, no em dashes, no new dependencies without reason. Never weaken or delete a test to get green.
- The design: `design/spec.md`, `design/decisions.md`, `design/calendar-direction.md` (the calendar follows a layout the owner said they really like: Amie's).

## Build and test

Rust stable and Zig (`apps/aevora/docs/building.md`, `zig.md`).

    cargo test --workspace --locked
    cargo clippy --workspace --all-targets --locked
    packaging/linux/package.sh
    packaging/windows/package.sh      # needs mingw-w64 and: rustup target add x86_64-pc-windows-gnu

## State

The new design is built and joined, with 45 review findings (`design/findings.md`) reported fixed by their fixers, and the old design removed. The last step (cleanup and docs) was interrupted and then saved as it was. See `TEST-RESULTS.txt` for what ran on the final commit.

## To do, most important first

1. **Independent check of the 45 findings in the real app.** Most fixes were only run in tests. Start with data safety: undo after restoring from the trash (7), page history (1 to 3), the timer question (4). Findings 1 and 4 were fixed twice, by two agents: confirm only one clean solution is left in `crates/core/src/history.rs` and the timer code.
2. **Read the docs** (`apps/aevora/docs/`, `README.md`, `THIRD_PARTY.md`) against the code. The docs pass was cut off.
3. **macOS build.** It needs a real Mac or GitHub's Mac runners; it cannot be built on Linux. `packaging/macos/package.sh` has never run. `ci/aevora-build.yml` is a draft workflow, never run; adding it to `.github/workflows/` and pushing needs the owner's yes.
4. **Windows.** Only tried under Wine. Test on real Windows: reminders, opening links and folders, file dialogs, display scaling, the agent connection.
5. Run `scripts/measure.sh` (speed, memory), `scripts/crash.sh` (forced-crash test) and `scripts/e2e-vouy.sh` (canvas link with vo.uy). None of these ran on the final version.
6. Compare the screens with the design in light and dark, at 1440, 760 and 480 wide.

## Known weak points

- At 760 wide, events starting less than 30 minutes apart show only a few letters.
- At 760, an open canvas panel covers part of the toolbar. Under about 885 wide with a wide sidebar, the tab strip is tight.
- Dragging between board columns shows a small label, not the card.
- "2-3pm" is not read as a time; "Pay 12.50" is read as one. Computer sleep counts as timer time.
- Only the page star and icon can be undone, not other favorites. Canvas undo takes back the last step even if an agent made it. Agent undo ends when the app closes, except for canvases.
- No right-to-left text order. Reminders only while the app runs. No encryption, no sync. Memory use is above the 100 MB goal with software drawing.
- Never tested with a screen reader or a real graphics card.
- Neither package is signed.
- The name "Aevora" is used by others: check before publishing.
- Some icons come from Vouy and are not in the free Hugeicons set: the owner should check the rights before publishing.
