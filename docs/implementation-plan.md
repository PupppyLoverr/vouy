# Vouy | Implementation and release plan

**Execution update.** See [branch status and test evidence](implementation-status.md) and the [304-row disposition ledger](implementation-ledger.csv). The plan and embedded file manifest below describe the starting snapshot. The status report supersedes its original pending/completed labels.


**Prepared 28 December 2026 · Baseline v0.1.45 · Windows Glide, release engineering and four independent source trees**

Start the production candidate from [mohameodo/vouy main](https://github.com/mohameodo/vouy/commit/cc628968a7e38cd0207d26e24cf4f3abaee7e88d). Restore the Windows changes from the fork plus the saved working edits. Test the result on Windows and compare it with Mac. Keep the four app sources on [PupppyLoverr/vouy](https://github.com/PupppyLoverr/vouy) and sync official code into the fork in one direction.

**Updated execution brief.** All development branches live in [PupppyLoverr/vouy](https://github.com/PupppyLoverr/vouy). The official repository is the upstream source. Keep every previous deliverable in scope. Implement Nexi-S2 on its own branch. Its code, optional dependency, weights, hooks, test fixtures and artifacts are excluded from this production release, even if the experiment succeeds.

| Destination | Verified head | Work remaining |
|---|---|---|
| [Official main](https://github.com/mohameodo/vouy/tree/main) | cc62896 | Read upstream changes before each integration. No direct production push |
| [Our main](https://github.com/PupppyLoverr/vouy/tree/main) | 4546c5d | Synced, zero behind. The only tree difference is source-archives. Complete the Design import |
| [Windows candidate](https://github.com/PupppyLoverr/vouy/tree/windows/glide-parity) | cc62896 | Restore previous changes and deliver all production Glide phases here |
| [Nexi-S2](https://github.com/PupppyLoverr/vouy/tree/experiment/nexi-s2) | 4b02596 | Observer port committed on cc62896. Complete branch-only evaluation and controlled integration |

**Start here.** The remote setup, initial sync and worktree creation have already happened. Recheck phase 01, export the saved patch in 02 and establish the control build in 03. Use the existing worktrees. Complete the independent app and Windows tracks. Phase 18 is a required deliverable with its own acceptance record. Never make production depend on its completion. All nine main donor conflicts are still open. No production release has been made.

## How to execute this plan

Work through the numbered phases in order within each track. For each change, record the base and result SHA, actual test command, platform, outcome, artifact location and any remaining risk. Record whether each donor change was ported, already covered, replaced, deferred or limited to the fork. A trial merge is evidence of text compatibility only. If a phase fails, keep the last passing commit, isolate the regression and continue independent work.

| Track | Phases | Dependency and completion |
|---|---|---|
| Foundation | 00–03 | Refresh heads, protect edits and establish a reproducible control build |
| Fork and applications | 04–06 | Can proceed after 01. Publish Design and sync upstream separately. Validate each app independently |
| Restore previous work | 07–10 | Requires 03. Finish the donor ledger and establish a clean restored baseline |
| Windows Glide | 11–17 | Requires 10. Deliver capture, input, local reactions, OCR, HUD, voice and resource controls |
| Nexi-S2 implementation | 18 | Required, branch-only. Keep separate binaries, build directories and test results. No release or production PR |
| Validation and delivery | 19–24 | Requires 17 for full parity. Release only tested functionality. Close the fork sync after production |

**Navigation** · [Branch decisions](#branches) · [Source contents](#sources) · [Conflicts](#conflicts) · [Windows](#windows) · [Benchmarks](#benchmarks) · [Release](#release) · [Full ledger](#ledger) · [File hashes](#manifest)

## 00. Confirm the baseline and destination


Use mohameodo/vouy as the release authority. The refreshed main checkout, origin/main, v0.1.45 tag and latest published GitHub release agree at cc628968a7e38cd0207d26e24cf4f3abaee7e88d. The local checkout is clean. The authenticated user has WRITE access. GitHub reports main is unprotected. Use a reviewed pull request and record the tested SHA regardless. This document is a plan. No production changes have been deployed.

Keep three deliverables separate. First ship the restored Windows fixes and tested Glide functionality. Maintain four isolated source trees on PupppyLoverr/vouy. Evaluate the older automation and Nexi experiments separately. Never merge fork main wholesale into the partner repo. That would add thousands of unrelated files and leave the actual Windows changes on a different branch.

| Local path | Purpose | Preserve |
|---|---|---|
| ~/vouy | Official main | Keep clean and available as the control |
| ~/vouy-codex-fixes | a998245 plus three edits | Preserve modified files, caches and untracked target in place |
| ~/vouy-pupppy-imports | Fork snapshot 4546c5d | Preserve the untracked Design directory until its import is verified |
| ~/vouy-windows-parity | windows/glide-parity | Existing production worktree tracking puppy/windows/glide-parity |
| ~/vouy-nexi-s2 | experiment/nexi-s2 | Existing experimental worktree tracking puppy/experiment/nexi-s2 |

<a id="branches"></a>
## 01. Refresh and inventory every branch

Behind and ahead counts are relative to official main. Conflicts come from independent git merge-tree trials. Counts across branches overlap and must not be summed.

| Repository and head | SHA | Behind / ahead | Conflicts | Action |
|---|---|---|---|---|
| mohameodo/main | cc62896 | 0 / 0 | 0 | Production baseline and current release |
| mohameodo/codex-fixes | a998245 | 13 / 1 | 1 | Already included in fork fixes. Use as a reference for the original 36 files |
| mohameodo/glide-merge-5e3dfed | cc8660d | 51 / 3 | 9 | Audit the native ABI, driver fallback, safety, persistence and 20-task benchmark for missing coverage |
| PupppyLoverr/main | 4546c5d | 0 / 2 | 0 | Upstream synced with original archive subtree intact |
| PupppyLoverr/windows/glide-parity | cc62896 | 0 / 0 | 0 | Existing production candidate |
| PupppyLoverr/experiment/nexi-s2 | 4b02596 | 0 / 1 | 0 | Existing observer experiment. Excluded from production |
| PupppyLoverr/codex-fixes | 28c9ca4 | 13 / 8 | 9 | Main donor for the Windows and feature restoration |
| PupppyLoverr/glide-merge-5e3dfed | cc8660d | 51 / 3 | 9 | Identical to the official experimental branch. Evaluate once |
| PupppyLoverr/devin/nexi-s2-decision-model | 8a931af | 13 / 8 | 29 | Historical donor only. The current port is on experiment/nexi-s2 |
| PupppyLoverr/new-coding-language-rewrite | 001801f | 17 / 10 | 0 | Preserve Dream separately. Official remote no longer has this branch |

### Refresh before every integration

1. Verify remote URLs and default branches. Fetch all heads from both repositories. The puppy namespace currently holds fetched references. Use the explicit fork URL or configure a named remote before pushing. Verify git status and the three worktree paths.
2. On clean official main run git pull --ff-only origin main. Compare git rev-parse HEAD with git ls-remote origin refs/heads/main. If the tip changed, recheck release notes, new platform capabilities, conflict lists, test baselines and the ledger. Never reset a diverged worktree.
3. Record the fork main, donor heads, official base and release tag. Recheck ancestry of a998245 and 28c9ca4. Save the local three-file binary patch separately. Create a fresh branch and worktree from the refreshed official SHA. Do not switch the saved worktree away from its branch.
4. Before merge, fetch again. If main moved, update the candidate and rerun all affected checks against the new combined tree. A successful run on the previous SHA does not approve a later merge commit.

Use these PowerShell commands from the official checkout. Stop on a nonzero Git exit code. Inspect unexpected local changes before pulling. Never use a forced update on a shared branch.

```powershell
Set-Location ~/vouy
git remote -v
git worktree list
git status --short --branch
git fetch --prune origin '+refs/heads/*:refs/remotes/origin/*'
git fetch --no-tags https://github.com/PupppyLoverr/vouy.git '+refs/heads/*:refs/remotes/puppy/*'
git ls-remote --heads origin
git ls-remote --heads https://github.com/PupppyLoverr/vouy.git
git pull --ff-only origin main
git rev-parse HEAD origin/main
git merge-base --is-ancestor a998245 puppy/codex-fixes
git rev-list --left-right --count origin/main...puppy/codex-fixes
```

Reproduce the conflict report using `git merge-tree --write-tree origin/main puppy/codex-fixes`. Exit 1 is expected for unresolved conflicts. Repeat for the older Glide and Nexi heads. Record other errors separately. Append new ledger entries if the heads have moved.

## 02. Protect working changes and create the candidate

1. Verify the saved diff covers only glide_pill.rs, pet_window.rs and view_pet.rs. Check staged changes separately. Keep any additional user changes intact and inventory them before proceeding.
2. Export a binary patch outside both repos. Use a new filename on subsequent exports. Preserve the original three files in their existing checkout. Never copy target, .zig-cache or generated native outputs.
3. Use the prepared Windows worktree for candidate code changes. Use a disposable trial tree for merge conflict inspection. Do not commit a blanket merge.

```powershell
$patch = Join-Path $HOME ("vouy-overlay-" + (Get-Date -Format yyyyMMdd-HHmmss) + ".patch")
git -C ../vouy-codex-fixes diff HEAD --binary --output=$patch -- app/src/glide_pill.rs app/src/pet_window.rs app/src/view_pet.rs
Get-FileHash -Algorithm SHA256 -LiteralPath $patch
git worktree list
Set-Location ../vouy-windows-parity
git status --short --branch
```

**Pass when** the export is nonempty, the candidate starts at the verified official SHA, the source worktrees remain unchanged and a rollback commit is recorded.

## 03. Capture a control build and baseline

Read CONTRIBUTING.md, docs/architecture.md and docs/ui-style.md at the pinned SHA. Match CI with stable Rust MSVC and Zig 0.17.1. Use Bun for project JS tooling. Keep app and engine boundaries, existing ACP contracts and project UI rules. Avoid new source comments and analytics. Keep credentials, raw screens, transcripts and personal content out of logs.

```powershell
rustc -Vv
cargo --version
zig version
bun --version
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
cargo build --locked --release --manifest-path app/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml
zig build test
python scripts/check_desktop_session.py target/release/vouy-app.exe
bun run check:release
```

Record startup time, first action, idle RAM and CPU, voice readiness, an accessible control click, a failed visual task, cancel behavior and installer version. Use a disposable Windows profile and test documents. Log toolchain failures separately from product regressions. Identify an equivalent Mac build from the same SHA for comparison. Run UI checks at normal size and 820 × 540.

<a id="sources"></a>
## 04. Verify the complete application inventory

3,341 regular files were compared with the supplied ZIPs. No extra local files or Git LFS pointer placeholders were found. Cargo metadata --locked --offline --no-deps read all three Rust workspaces. A separate manifest scan found no missing explicit local path entries. These checks establish archive integrity and workspace structure. They cannot prove buildability, external service availability, history or that the author included every intended file.

| Source root under source-archives | Files | Contents, prerequisites and next check |
|---|---:|---|
| aevora-source/apps/aevora | 474 including sibling handoff and licenses | Local productivity suite with tasks, projects, calendar, Markdown notes and a collaborative canvas. Rust egui/eframe, four workspace packages and Zig geometry. Preserve sibling handoff and license folders. In a temporary profile create a task, link a note, edit a canvas, reopen and verify offline storage. Check the documented naming limitation before public branding. |
| vouy-dream-work/dream-trial | 509 including fixes and handoff | Experimental Dream implementation of the Zig engine, launcher, contracts, conformance tests and packaging. All 508 files other than HANDOFF.md match the branch by Git blob. Keep both handoff variants in the record. Obtain the separate Dream compiler at the documented baseline, apply the supplied fixes once in a sandbox and record its hash. Use VOUY_BIN and a temporary HOME with mock providers. Compare with current Zig. The handoff targets desktop 0.1.41, so revalidate 0.1.45 compatibility. |
| vouy-video-0.2.0-source/VOUY-Video | 1,505 including license and handoff | Rust/GPUI timeline editor with multicam, effects, colour, audio, export, AI and MCP tools. 34 workspace packages. Follow the FFmpeg build instructions. The handoff references .github/workflows/vouy-video.yml, absent from the ZIP. Recover from the author's bundle or recreate and review independently. Test import, trim, undo, save, reopen and export on native Windows. The README describes Wine-only Windows testing and no native Mac build. |
| vouy-design-0.4.0-source-only/vo.uy-design | 853 | Rust/GPUI vector and UI editor with components, variables, animation, Figma import, local documents, export and agent integration. Ten workspace packages including vendored design libraries. Keep separate from official design-3d. Build on real Windows, exercise normal DirectComposition first, then the documented fallback if blank. Test save/reopen, fonts, SVG export, animation and the installer. Mac packaging is unverified. |

| ZIP | Regular files | SHA-256 of original ZIP |
|---|---:|---|
| aevora-source.zip | 474 | `3ec3ee7c6e8ceefdb04d24869d063e963d6d99a75b2714efe2e2dfc8e805a13d` |
| vouy-design-0.4.0-source-only.zip | 853 | `41e41df5570716156325bd92144c3aa77b09efd3fa2baf88d712ebcd429cc725` |
| vouy-dream-work.zip | 509 | `474dff2427baa785460eef384b9e6905735ac43beeb84ab79a565d4d8601e61a` |
| vouy-video-0.2.0-source.zip | 1505 | `fd8df5b0b8451edf183bc65dc8ee49367fe5997015486e683b4e5f77be130088` |

The directory above each listed app root is the preservation boundary. Include sibling licenses, handoffs, patches, test assets, vendored libraries, dotfiles and lockfiles. The file manifest at the end maps original ZIP names to the extracted paths.

## 05. Publish the Design snapshot and synchronize the fork

1. The first three archives are published at a515c5a. Design was extracted locally under the fork worktree and is uncommitted. Record its ZIP SHA-256, review files for private material, embedded credentials, oversized binaries and distribution notices before public upload. Keep license and third-party notices. Stage only the Design directory on a fork-only branch. Compare every staged blob with the manifest, including ignored source files. Reject unexpected files, gitlinks or generated build output.
2. Add a short fork index outside the snapshots with app root, README, build prerequisites, supported OS evidence and source version. Preserve original names to avoid rewriting existing paths. Review source scripts before running builds. Use separate Cargo targets, caches, temporary profiles, package IDs, ports and installer outputs per app. Scope MCP registrations per app and test each with the others closed.
3. The upstream sync is complete at 4546c5d. Recheck with git rev-list --left-right --count origin/main...puppy/main. The first number must be zero. Verify the three original archives match a515c5a before adding Design. Keep all four apps outside root build inputs and workflows.
4. After fork review, verify destination PupppyLoverr/vouy and dry-run the push. Verify all 3,341 files against Git blobs on the resulting remote head. Remember that .gitattributes export-ignore patterns can remove tests from GitHub source ZIPs. Compare an exported package if distributing it. A normal clone is the reference copy.
5. After each official release, repeat the one-way sync and subtree checks. Serve separate app releases only after platform-specific testing. If the partner later wants these projects upstream, use separate reviewed imports per app.

**Branch order.** Use imports/source-archives at the synchronized 4546c5d in the existing imports worktree, retaining the untracked folder. Review all 853 files before staging. Compare ignored entries with the manifest before including them explicitly. Inspect the staged name list and require every change to be an addition under source-archives/vouy-design-0.4.0-source-only/. Verify bytes from Git objects, since line-ending filters can change a staged file. Keep the index README in a separate commit. Push to the explicit fork URL, never the inherited origin of the shared worktree. Refresh fork main before integrating and preserve unrelated changes. Confirm the fork branch and all four trees after merge.

## 06. Validate each project independently

| Project | Build and functional checks | Stop condition and recovery |
|---|---|---|
| Aevora | In apps/aevora run locked Cargo metadata, workspace tests and release build with its Zig dependency. Create a project, recurring event, note and canvas in a temporary data folder. Reopen offline and verify links and edits. | If packaging or geometry fails, retain the original snapshot and fix in a separate app branch. Review licensing and working name before distribution. |
| Dream | Place the trial beside compatible app and src directories in a throwaway checkout. Verify the compiler baseline in HANDOFF.md, apply its patch set once and run conformance against both engines with fake providers. Exercise Windows paths, cancellation, streaming and memory. | Never use the real user profile. Inspect allocator assumptions before changing compiler versions. Preserve the default Zig engine until parity is documented. |
| Video | Follow the FFmpeg setup for the target OS. Run workspace tests and build vv-desktop in release mode. Use locally generated test footage to verify import, trim, undo, save, reopen, export, frame count and audio sync. Verify the MCP tool acts on the intended timeline. | Recover the missing workflow from the author or create a scoped workflow. Require native Windows and Mac results before advertising those packages. |
| Design | Run locked workspace tests and release build. Build the Windows installer with packaging/windows/build.ps1 in a clean runner. Test DPI scaling, original shapes, fonts, components, animation, local save/reopen and SVG output. | If the window is blank, compare GPUI_DISABLE_DIRECT_COMPOSITION=1 for that process only. Record GPU and driver. Do not impose a global workaround. |

For each Rust project run `cargo metadata --locked --format-version 1`, `cargo test --workspace --locked` and the project's documented build in a clean checkout. Record any unsupported targets or required native dependencies. Validate side-by-side launch, uninstall isolation and app-specific storage. Preserve source snapshots by placing fixes on distinct commits. Standalone build failures do not block an unrelated Vouy Windows fix.

## 07. Select donor work and define review units

1. Refresh both remotes, pin SHAs, and rerun git merge-tree --write-tree if either head moves. Compare against the common base, not against fork main with its archives. Save an external binary patch of the three working edits and verify their hashes again. Never copy target, native build output or Zig caches.
2. Use the existing windows/glide-parity checkout. In a disposable worktree trial-merge 28c9ca4 without committing. Use the combined tree as a reference. Port by feature with tests and small revertible commits. Avoid a wholesale merge of fork release workflows and unrelated changes.
3. Maintain a ledger for all 89 fork files and three working edits. Mark each ported, equivalent upstream, superseded with reason, or fork-only. Separate shared Windows fixes, provider/CLI changes, unrelated platform fixes and packaging into reviewable commits. Never apply a998245 twice.
4. Build upstream first and save baseline results. Repeat after restoration, capture, input, UI and final integration. Use the repo-pinned Rust MSVC and Zig versions, locked Cargo dependencies and separate target directories. Record existing failures separately.
5. Keep the upstream candidate free of source-archives, private paths, build products, test recordings from personal sessions and fork publishing triggers. Merge the tested branch into a staging branch off PupppyLoverr/main to check compatibility with archives. Compare the archive subtree hash before and after. Submit only the clean code branch for upstream review when authorized.

<a id="conflicts"></a>
## 08. Resolve the nine primary conflicts

Git trial merge of cc62896 and 28c9ca4 found 9 conflicts, 13 other files touched on both sides and 67 fork-only changes. Local a998245 alone conflicts only in app/src/main.rs. Clean merges still require behavioral checks.

| Conflicting path | Resolution | Acceptance check |
|---|---|---|
| .github/workflows/build.yml | Keep upstream CI, signing and DMG changes. Isolate fork prerelease triggers. Port required Windows packaging steps separately. | Validate workflow and build installer without publishing. |
| app/apple/glide_hud.swift | Keep upstream live cards, pointer and HUD. Review fork callbacks and lifecycle changes individually. | Mac HUD opens, answers and closes once. |
| app/apple/voice.swift | Preserve current pause and transcript joining. Reconcile fork dictation and cancellation callbacks. | Mac voice tests cover pauses and interruption. |
| app/src/config.rs | Combine defaults and migrations for custom providers, harnesses and offline options. | Round-trip old and new profiles without overwriting user settings. |
| app/src/glide.rs | Keep live frame, reflex, streaming and model escalation logic. Port saved tasks, retry and recovery behavior against current traits. | Resume without replaying completed input or bypassing approvals. |
| app/src/glide_tests.rs | Adapt fake desktop and model interfaces. Keep both sets of cases and benchmark hooks. | Run both regression suites plus stop, denial and stale-frame cases. |
| app/src/main.rs | Combine module declarations, platform guards and startup wiring once. | Windows build and Mac/Linux compile checks. |
| app/src/model_catalog.rs | Reconcile dynamic harness lists with upstream multi-model providers and effort settings. | No duplicate or stale IDs. Check fallback and explicit selections. |
| app/src/view_glide.rs | Unify task restoration, idle throttling and new HUD, capture, background work and chat state. | Start, stop, reopen and resume without duplicate workers or stranded prompts. |

| Clean in trial | Required follow-up |
|---|---|
| app/src/{app,brand,engine,glide_pill,preview,threads}.rs | Check idle wakeups, visual state, startup and worker shutdown. |
| app/src/{view_chat,view_crew,view_extensions,view_settings,voice}.rs | Check provider selection, dictation routing, permissions and persistence. |
| src/builtins/commands.zig and src/core/cli/cli_ask.zig | Check offline CLI, streaming and command compatibility. |
| 67 fork-only files | Review Windows UIA, desktop daemon, ACL, MCP, overlays, RAM, voice installation, harnesses, offline mode, packaging and tests. Run Windows MCP smoke tests. |
| Uncommitted glide_pill.rs, pet_window.rs and view_pet.rs | All three passed git apply --cached --check against the trial tree. Apply after committed fixes. Verify transparent edges, click-through, focus and mixed-DPI positioning. |
| Three source snapshots | No Git overlap. Keep outside the code branch. Audit recursive tooling separately. |

Resolve the configuration and module boundary first, then the engine traits, UI callbacks, tests and platform code. Keep upstream build.yml as the starting point. Inspect combined behavior in each automatically merged file. Run `git diff --check` and `git ls-files -u` before each commit. Require no conflict markers or unresolved index entries. Record the final handling of every donor row in Appendix A.

## 09. Restore the remaining Windows and product changes

| Commit group | Implementation work | Verification |
|---|---|---|
| Windows targeting and overlays | Reconcile desktop.rs, windows.zig, windows_uia.zig, daemon and pet window positioning. Apply the saved patch once after the committed donor changes. Use git apply --check before git apply. Resolve drift per hunk. | Transparent areas pass through clicks. Controls receive clicks. Verify focus, multiple windows, taskbar, mixed DPI and pet movement. Compare the three final diffs to the saved edits. |
| MCP and profile permissions | Reconcile windows_acl.c, registration and host verbs. Preserve restrictive profile permissions and useful failure messages. | Build debug with the same target directory, then run python scripts/test_windows_mcp.py target/debug/vouy-app.exe. Verify registration, discovery, cleanup and rejection of a publicly readable test profile. |
| Providers and ACP | Compare each harness, live model list, custom provider edit flow, default choice and effort controls. Restore useful CLI behavior without reintroducing retired bridges. | Test a mock provider, invalid configuration, unavailable CLI, catalog refresh, offline start and explicit model selection. Preserve earlier profile settings. |
| GPUI, database and memory | Reconcile RAM management, backdrop, idle throttling, task resume, database updates and retrieval. Wake immediately on input. | Compare cold/warm launch, memory after repeated sessions, chat recovery and task state using copied fixtures. Check that active work does not stall. |
| Voice, offline and packaging | Preserve Windows microphone and speech install fixes. Separate offline CLI, Linux/macOS compatibility and fork prerelease jobs. | Verify missing voice pack, retry, no network in offline tests, package contents and no unexpected release trigger. |

## 10. Freeze the restored baseline

Run phase 03 again on the restored branch. Capture differences from untouched upstream. Run Glide tests, MCP and dictation fixtures, provider compatibility tests and launch/exit loops. Save the passing SHA before adding new native capabilities. Resolve new failures or quarantine the smallest responsible change. Do not mark a feature restored solely because Git accepted it.


<a id="windows"></a>
## 11. Implement Windows live screen capture

1. Inventory every Mac action, HUD event, voice event and platform gate against Windows. Track working, partial, missing and platform-specific items. Include preview.rs, view_glide.rs, glide.rs, glide_eyes.rs, glide_hands.rs, Swift HUD/voice/capture and both Zig drivers. Turn each gap into a test. Retain working shared streaming, instant commands, model selection and prewarming.
2. Restore Windows fixes first. Exercise pet and pill overlays, desktop targeting, MCP discovery, permissions, ACP selection, idle RAM and voice install. Keep user profiles and credentials outside tests. Establish a rollback commit.
3. Implement a Windows capture worker behind eyes_start, eyes_copy, eyes_stop and eyes_text. Prototype DXGI Desktop Duplication and Windows Graphics Capture on the same scenes. Select by frame age, reliability, overlay exclusion and CPU. Reuse bounded BGRA buffers, publish the latest numbered frame and avoid image files on the hot path. Handle row pitch, display rotation, negative origins, mixed DPI, monitor changes, lock, sleep and device loss. Connect desktop preview and remove Mac-only lifecycle gates where appropriate. Respect capture settings, stop on permission loss, discard stale frames and fall back to UIA when unavailable.
4. Add mouse_down/up, key_down/up and nudge to src/desktop/windows.zig and validate the Rust bridge. Use native input, correct modifier ordering and shared coordinate conversion. Track only Glide-owned inputs. Release on cancel, timeout, error, focus loss and shutdown. Test with a local target window. Report unsupported protected surfaces without retry loops.
5. Connect existing Rust detection, screen settling and glide_hands actions. Test draw, drag, throw, hold, relative motion and color reactions. Reject outdated frames, cap retries and confirm no model calls in the local reaction loop. Verify slow-loading and animated windows.
6. Prefer UI Automation for named controls. Add local Windows OCR for inaccessible text with normalized bounding boxes. Cache by changed region, language and display scale. Keep OCR off the frame loop. Handle missing language packs and image-incapable models gracefully.
7. Match user-visible HUD behavior with GPUI and native Windows APIs. Cover pointer labels, highlights, light/dark contrast, voice bars, question and folder cards, approvals, task steps, history, background handoff and cancellation. Verify click-through outside controls, keyboard navigation, focus restoration and that overlays cannot trigger themselves.
8. Restore voice installation and mic fallback. Test listen-only mode, local dictation, name recognition, partial result joining, short pauses, interruption, output cancellation and engine warm-up. Measure end-of-speech to first action separately from transcription accuracy.
9. Profile before optimizing. Gate inactive workers, reuse buffers and keep input independent of network and rendering. Recheck memory after repeated starts and stops. Preserve the existing no-capture path and allow individual backends to be disabled if regressions occur.
**Implementation detail.** Use preview.rs as the platform boundary. Connect view_glide.rs capture start, desktop preview, cancellation, session teardown and delayed idle stop. Review each macOS conditional individually. Keep the Swift implementation intact. Reuse glide_eyes.rs for frame renewal, screen fingerprints and region detection. Return a monotonically increasing frame ID, dimensions, stride, timestamp and monitor transform with each frame. Reset the generation on device or display change so old callbacks cannot act in a new session.

- Profiling experiment. Render a moving test window and an idle scene. Compare capture-to-consumer frame age, duplicated frames, GPU copies and CPU utilization on both backends. Use a bounded latest-frame buffer and avoid encoding every image.
- Permission and lifecycle. Start only for enabled, authorized work. Explicit cancellation or revocation must stop processing immediately. Ensure pending idle callbacks cannot stop a newer session. Exclude overlays where possible, otherwise mask them or temporarily hide them during observation.
- Exit test. Reconnect a monitor, switch DPI, lock and unlock, deny capture and restore it. Verify current frames or an explicit fallback. On failure, use accessible controls where possible and request help when vision is required.

## 12. Implement continuous Windows input

Extend src/desktop/windows.zig and the existing desktop bridge with key_down, key_up, mouse_down, mouse_up and nudge. Validate request types and coordinates. Use native input with correct modifier sequence, virtual desktop scaling, negative origins, relative deltas and DPI transforms. Reuse glide_hands.rs for hold timing and cancellation. Preserve the existing maximum hold limit.

1. Track inputs pressed by this session, their focus target and deadline. Avoid releasing physical keys owned by the user. Handle partial dispatch and repeated cancellation idempotently.
2. Before dispatch, verify target identity, authorization, stop token and frame generation. Release held inputs on cancellation, failure, focus loss, timeout and normal shutdown. Surface blocked or elevated windows clearly.
3. Test a harmless local canvas with overlapping mouse and key holds, a drag crossing monitors, rapid cancellation, and termination while a key is held. Reject unsupported commands rather than improvising a click.

**Pass when** each press is paired with a release, no stray input reaches the next window and the hot path uses no shell or process launch.

## 13. Connect local reactions and adaptive timing

Drive local color detection, target selection, aim, draw, drag, throw and hold with the newest frame. Preserve the upstream 64 × 40 fingerprint and settling logic as a control. Measure before changing thresholds. Keep exact calculations in shared Rust. Deduplicate repeated detections, discard stale geometry and cap observation loops.

- Verify a single intended action on a moving target, two similar targets, no matching target, slow animations and a disappearing window.
- Verify cancellation between observation and dispatch. Confirm actions with external consequences still respect the existing approval path.
- Count planner calls separately from native iterations. A configured reflex must take zero further model requests while observing and acting locally.

## 14. Add OCR, UI Automation and visual fallback

Use UI Automation for named controls and actions. Where surface text is unavailable, route eyes_text to local Windows OCR on selected regions. Cache only within the session using the changed region, display generation and language. Translate OCR boxes into the same coordinate space as click targets. Never reuse a cached target after the window or DPI changes.

Test an accessible form, a canvas-only label, small fonts, mixed scaling, duplicate labels, missing OCR language pack and a provider that cannot accept images. When confidence is low, reobserve or ask. Send images only through the intended authorized visual path. Verify that OCR delays do not block the capture worker or stop button.

## 15. Complete the Glide interface

Compare app/apple/glide_hud.swift with view_glide.rs, glide_pill.rs, pet_window.rs and view_pet.rs. Map every Mac event to an existing shared handler, a Windows implementation or a documented platform exception. Use existing fonts, icons and GPUI styling. Retain a keyboard-accessible stop action.

| Scenario | Required outcome |
|---|---|
| Show, move, minimize and reopen | Pill and panel stay on screen, preserve focus and remain readable on light and dark backgrounds |
| Pointer, annotation and target labels | Accurate positioning across scales. No self-detection or click interception outside controls |
| Permission, question and folder selection | Exactly one response is delivered. Escape, denial and window closure cannot imply approval |
| Long task and background handoff | Visible checklist, notes, history and consent. Resume does not replay side effects |
| Restart and cancellation | No orphan HUD, stale reply channel, active capture or held input |
| Accessibility and layout | Full keyboard navigation, readable screen-reader labels and no clipping at minimum size |

## 16. Restore voice and dictation parity

Trace shared voice state, Windows dictation, microphone fallback, voice_engine, voice_install and voice_sherpa. Preserve model prewarming while speech is active, listen-only mode, interruption, mic selection, partial transcript joining, waveform feedback and speaker cancellation. Distinguish pack chunk size from actual end-to-end delay.

Use synthetic or consented fixtures for app names, hesitation, speech split across a pause, silence, noise and microphone disconnection. Compare transcript correctness, premature cuts, duplicate commands, end-of-speech to first action and time to stop. Simulate a missing pack and failed installation. One utterance may produce one intended action sequence. Never retain raw recordings in production diagnostics.

## 17. Profile and control overhead

Measure cold and warm launch independently. Trace frame acquisition, copies, OCR, planner start, first streamed line, dispatch, UI response and voice finalization using monotonic timestamps. Preserve instant commands, accessible scene descriptions, line-by-line streaming, fast model choice, engine prewarming and stronger-model fallback. Confirm model selection respects user settings.

Profile memory allocations, screenshot copies, foreground wakeups, idle CPU, GPU utilization and thread handles. Avoid unbounded queues, repeated process launches, background polling on idle and heavy work on the UI thread. Compare one change at a time against phase 10. Provide a working fallback for disabled capture, unsupported input and missing OCR. Record each accepted optimization and any accuracy trade-off.

## 18. Complete Nexi-S2 in isolation and recover applicable older work

### 18A. Experimental implementation contract

1. Use only ~/vouy-nexi-s2. Verify the current branch is experiment/nexi-s2 and its push remote is puppy. Never use devin/nexi-s2-decision-model as a merge source. The last three donor commits informed the port. Generated targets were excluded.
2. The optional nexi-shadow feature passes the current scene, task and local history to the observer. It reports action class, candidate index, confidence and elapsed time without printing the goal or control labels. It has no dispatch path. Missing weights disable observation. Two runtime parity tests and three isolated adapter tests passed. Locked Cargo metadata resolved. Full desktop and real-checkpoint runs remain open.
3. Build on a Windows MSVC development host with Zig 0.17.1 available. Run the commands below. Verify the normal planner produces the same actions with the feature absent, with a missing checkpoint and with observation enabled. Check cold load, steady state, cancellation latency, corrupt weights and bounded memory use.
4. Use only a trusted, licensed checkpoint supplied for evaluation. Record hash and provenance. Keep the fixture for parity tests only. Never substitute it for a trained model. Benchmark multiple display scales, Windows UIA roles, ambiguous labels, repeated controls, scrolling and stale scenes. Verify the AX and UIA role mapping against actual captured test controls. Record abstentions and wrong-target counts separately.
5. Implement the next action-routing experiment only here. Start with a fake desktop and allowlisted reversible test controls. Route any proposed action through the existing policy and approval logic. Reject changed targets, duplicate labels, sensitive actions, missing permission, cancellation and unsupported inputs. Verify the effect before another prediction. On uncertainty return to the planner without repeating an action.
6. Keep the experiment unmerged. Document accuracy, side effects and timings in the experimental branch. A separate explicit future release decision is required for promotion. No automatic merge after tests pass.

```powershell
Set-Location ~/vouy-nexi-s2
git status --short --branch
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
cargo test --locked --manifest-path nexi-s2/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml --features nexi-shadow nexi::
cargo check --locked --manifest-path app/Cargo.toml
git push --dry-run puppy HEAD:refs/heads/experiment/nexi-s2
```

### 18B. Other donor decisions

- Older Glide. The nine conflicts are app.rs, crew.rs, integrations.rs, preview.rs, view_crew.rs, view_extensions.rs, view_glide.rs, view_sidebar.rs and windows_dictation.rs under app/src. Compare each capability with current Rust and Zig APIs. Port missing test cases before implementation. Avoid introducing the old root Cargo workspace, duplicate drivers, second persistence store or parallel permission system.
- Nexi. Compare the last three commits from 924dbb8 to 8a931af. Exclude nexi-s2/target, duplicated older provider changes, version rollbacks and generated files. The app expects NEXI_S2_MODEL. A test model is present. A verified production checkpoint must be sourced and evaluated separately. Default off. First replay synthetic UI trees in shadow mode, measuring accuracy, latency, coverage and false actions. Require the normal action policy and confirmations, reject ambiguous or stale matches and fall back to the current planner. Keep Nexi out of the release critical path.
- Other fork additions. Split CLI harnesses, model lists, offline support, dictation, memory changes and packaging from core Glide commits. Compare behavior with current upstream before accepting each. Preserve Linux and Mac fixes as distinct reviewed changes. Keep fork-only automation out of official workflows.
- Dream. Avoid a second copy at the repo root. Use an isolated checkout for relative references to app and src. Never enable an experimental engine in a shipped installer by default.

For Nexi, evaluate held-out synthetic scenes including near-duplicate controls, unknown actions, destructive labels and changed windows. Log only aggregate local measurements. Measure wrong-target rate, abstentions and latency against the existing planner. No unattended decisions on sensitive actions. Missing weights or an unverified distribution license leave the experiment disabled. Treat the branch README performance figures as unconfirmed.

<a id="benchmarks"></a>
## 19. Verify performance against macOS

Use the fork's simulated Glide benchmark for logic regressions. Add a native desktop harness with a controlled moving target and timestamps for presentation, frame arrival, detection, input dispatch, target response and visible completion. Run matched release builds on actual Windows and Mac machines. Pin model, provider, effort, display resolution, refresh rate, workload and network conditions. Separate cold and warm starts and local from model-driven tasks. Record hardware, at least 30 repetitions per scenario, median, p95, failures and raw results.

| Scenario | Proposed acceptance gate |
|---|---|
| Capture on changing 60 Hz content | Target 60 FPS. Track dropped frames and p95 frame age. No stale actions after reconnect. |
| Local reactions | Target p95 under 50 ms from target appearance to delivered input and under 5 ms for dispatch alone. |
| Recognized commands | Target p95 under 100 ms to dispatch, excluding app launch time. Zero model requests. |
| Matched end-to-end tasks | Target Windows median and p95 no slower than Mac with equal or better success. Investigate any gap over 10%. Report smaller gaps honestly. |
| Stability and consent | No stuck inputs, accidental approval, duplicate action or capture after shutdown. Run 100 start/stop cycles and a 30-minute soak. |
| Resource use | Compare idle CPU, GPU, RAM, thread and handle counts against baseline. Investigate sustained growth. |
| Regression coverage | Locked Rust build/tests, Zig suite, Windows MCP and dictation checks, installer smoke test, Mac and Linux CI. |

Deliver a reviewed conflict ledger, clean branch diff, per-feature test results, benchmark table and rollback commits. A Windows-only run cannot establish Mac parity. Keep unmeasured results explicitly open.

Use three comparison points covering untouched official Windows, restored Windows and final Windows. Add matched official Mac results. Measure physical input-to-visible response separately from software dispatch. For a frame-based reference use a controlled animation and log the frame on which the target appeared and the frame acknowledging the action. Do not infer a 60 FPS result from a configuration constant.

| Metric | Windows control | Restored | Candidate | Mac control | Verdict |
|---|---|---|---|---|---|
| Cold and warm ready time | Pending | Pending | Pending | Pending | Open |
| Moving scene FPS and p95 frame age | Pending | Pending | Pending | Pending | Open |
| Local reaction median / p95 | Pending | Pending | Pending | Pending | Open |
| Native dispatch p95 | Pending | Pending | Pending | Pending | Open |
| Voice finalization to first action | Pending | Pending | Pending | Pending | Open |
| End-to-end success and errors | Pending | Pending | Pending | Pending | Open |
| Idle CPU, RAM, GPU and handles | Pending | Pending | Pending | Pending | Open |

A missing Mac comparison keeps parity unverified. A faster failure is still a failed task. Keep failed trials in the denominator and retain raw samples in the test workspace.

## 20. Exercise regression and upgrade paths

- Windows. Run standard and high-DPI displays at 100%, 125%, 150% and 200% where supported. Include mixed monitors, rotated display, sleep, user lock, long sessions, no microphone, offline provider, canceled approval and rapid stop/start.
- macOS. Verify the original live capture, Swift HUD, voice and DMG build against the shared changes. Linux. Verify launch, typing, keyboard shortcuts, desktop fallback and packaging.
- Data. Use fresh and copied disposable profiles. Test older settings, custom providers, chat history, memory and interrupted tasks. Simulate disk-full or failed writes only in an isolated fixture. Verify known-good backups and restoration.
- Distribution. Inspect each installer and unpacked directory for accidental source archives, experiment binaries, credentials, test recordings and build caches. Check license notices and signer details. Test install, update, launch, uninstall and reinstall.
- Failure rule. Block publication for account or data loss, unapproved input, unsupported migrations, stuck keys, failed signing requirements or broken updates. Disable a failing optional backend and repeat affected tests before reconsidering release.

<a id="release"></a>
## 21. Prepare the code-only review and release candidate

### Mandatory production isolation check

Run this on the Windows candidate before opening the cross-repo PR and repeat the tree checks on the final release commit. Check for copied code as well as merge history. Stop if any check fails. Keep experimental workflows away from signing credentials and publication jobs. Only the reviewed official release SHA may enter the release workflow.

```powershell
Set-Location ~/vouy-windows-parity
if ((git branch --show-current) -ne 'windows/glide-parity') { throw 'Wrong checkout' }
git fetch origin main
git merge-base --is-ancestor origin/main HEAD
if ($LASTEXITCODE -ne 0) { throw 'Refresh candidate against upstream first' }
git merge-base --is-ancestor 4b02596 HEAD
if ($LASTEXITCODE -ne 1) { throw 'Unexpected experiment history or missing reference' }
$excluded = git ls-tree -r --name-only HEAD -- nexi-s2 app/src/nexi.rs source-archives
if ($LASTEXITCODE -ne 0 -or $excluded) { throw 'Unexpected candidate paths or tree error' }
git grep -inE 'nexi[-_ ]?s2|nexi-shadow|mod nexi|crate::nexi' HEAD -- app/src app/Cargo.toml app/Cargo.lock src
if ($LASTEXITCODE -ne 1) { throw 'Review experimental references or search failure' }
git push --dry-run puppy HEAD:refs/heads/windows/glide-parity
```

Also inspect the resolved dependencies, staged installer and update packages. Reject model checkpoints, test-model.bin, feature flags, shadow logs and experiment artifacts. The pull request must use PupppyLoverr:windows/glide-parity as head and mohameodo:main as base. Never use the fork main or experiment branch as the production PR head.

### Proposed review sequence

| Change set | Evidence required before merging |
|---|---|
| Baseline and regression harness | Reproducible upstream build, existing failures, conditional feature matrix and saved local patch hash |
| Restored Windows fixes | All donor changes accounted for, overlays, UIA, MCP, provider and memory regression tests |
| Capture and desktop inputs | Native Windows trace, no stale frames, held-input cleanup, multi-monitor and denied access tests |
| Visual reactions, OCR and HUD | Controlled desktop tasks, no overlay feedback, correct permissions and recovery |
| Voice and performance | Matched Mac/Windows timings, speech tests, resource soak, cancellation and idle cleanup |
| Release candidate | Clean diff, platform checks, installer upgrade, data migration and rollback drill |

1. Establish known-good artifacts. Save v0.1.45 checksums, current update metadata, config and database schema versions. Recheck the latest release before cutting a new version. Pick the next unused version according to scope. Review app/Cargo.toml, lockfile, src/version.zig, package references and changelog. Never overwrite v0.1.45.
2. Run locked Windows builds and tests, repo Zig tests, scripts/check_desktop_session.py on the release executable, restored MCP checks, installer smoke tests and node scripts/check-release.mjs on the tree and unpacked artifacts. Verify a clean install, upgrade from the current release, first launch, account/provider migration, offline startup and uninstall using disposable profiles. Test real Windows monitors, scaling, sleep/wake and mic changes. Record every failure, owner and rerun.
3. Review the complete diff against current official main. Block archives, local machine paths, credentials, generated targets, test-only models and fork release triggers. Preview the exact destination with a dry-run. Push the code-only review branch and open a PR to mohameodo/vouy main during implementation. Attach the ledger, benchmarks, remaining limitations, migration and rollback results. Obtain partner review of shared behavior.

From the candidate worktree, inspect `git diff --stat origin/main...HEAD` and `git diff --name-only origin/main...HEAD -- source-archives`. The second result must be empty. Confirm the push URL belongs to PupppyLoverr/vouy before `git push --dry-run puppy HEAD:refs/heads/windows/glide-parity`. The fork import worktree can share the same origin remote. Always check its explicit destination separately.

## 22. Build, verify and stage the exact release

4. The current .github/workflows/build.yml is workflow_dispatch with read-only contents permission. A main push alone does not publish a release. Dispatch the all-platform build on the tested candidate and repeat on the final merged SHA. Verify runner logs, Windows signatures where configured, Mac packaging, Linux packages, version output and checksums. Confirm release and hosting access separately from repository WRITE access.
5. Prepare a draft GitHub release and a separate staging output directory for scripts/release.ts. Clear VOUY_SITE_DEST in the staging process and omit --upload to avoid an accidental site upload. Validate the published platform matrix against the prior release, SHA256SUMS, update metadata, download URLs and installation from staging. Check that clients with the old version see the intended update. Keep existing download paths available.

Record the workflow run ID, source SHA, platform, file name, byte count, SHA-256, signing result and installation report. Compare against the current distribution list including SHA256SUMS, vouy-app.exe, VouySetup.exe, the Windows ZIP, both Mac architectures, Vouy.app.zip, Vouy.dmg, both Linux architectures and Vouy.AppImage. Investigate missing targets. Never label artifacts built from a different commit as the final build.

## 23. Pilot, publish and verify production

6. Pilot with the partner and a small Windows group before publication. Block on data loss, approval bypass, stuck input, persistent blank windows, broken upgrades or unverified signing requirements. Publish the reviewed tag and artifacts only from the approved SHA. Verify the configured update host and publish its metadata after files are available. Download released artifacts independently and recheck hashes, launch, updater and version. Record URLs and timestamps.

For the pilot, run the same tasks on an existing install and a clean machine. Record actual version, update availability, capture behavior, voice, provider session recovery and uninstall. Verify public downloads against the signed-off hash list before updating clients. Keep the previous version downloadable and do not replace an existing release tag.

## 24. Monitor, roll back if necessary and reconcile both repositories

7. Monitor launch failures, crash reports, capture failures, stale input, memory growth and updater errors from local test diagnostics or voluntarily supplied pilot reports at launch and after 24 hours. On a serious regression, pause distribution, restore the previous update metadata and disable the affected backend where supported. Use a tested compatible rollback installer or a higher-version corrective release. Do not downgrade migrated databases blindly. Restore from backup only through the tested data recovery path. Revert the smallest responsible changes through a PR. Preserve released tags and history.

After a successful rollout, fast-forward or merge the official release into the fork through its dedicated sync branch. Compare each source tree hash with phase 05. Retain the saved worktree and old branches until their useful changes are confirmed. Do not delete the user's backups as part of release cleanup.

### Final sign-off

- [ ] Record actual candidate, merged main, release tag and fork SHAs.
- [ ] Attach the reviewed ledger, per-feature parity matrix and explicit deferrals.
- [ ] Confirm original edits remain recoverable and all four app sources match the embedded manifest or a documented successor.
- [ ] Confirm the Mac comparison and Windows release tests have recorded evidence.
- [ ] Confirm no fork-only artifacts entered the official package.
- [ ] Record installer hashes, stage and production verification results, fallback version and rollback drill.
- [ ] List remaining platform-specific limitations and blocked experiments.

- [ ] Verify zero Nexi-S2 paths, dependencies, model artifacts, adapter calls or experiment merges in the production candidate and release.
- [ ] Record the experiment SHA and separate test findings. No production promotion.

## Completion criteria

Close the plan when the fork has four verified independent trees, every donor file has a recorded decision, no standalone app code enters Vouy packages, platform and migration tests pass, the release and updater serve the verified SHA, and rollback has been exercised. Report any unmeasured Mac parity or missing standalone builds explicitly. Keep optional experiments separate from production readiness.


<a id="ledger"></a>
## Appendix A. Complete 304-row change ledger

Each row is a source-path pair. The same file can appear in multiple source branches. The two identical older Glide heads share a single comparison. The original 36-file donor is contained in the newer fork branch. The three local edits have their own rows.

<details>
<summary>Expand full merge ledger as CSV (304 rows)</summary>

```csv
Source,Commit,Path,Trial against cc62896,Disposition,Implementation
puppy/codex-fixes,28c9ca4,.github/workflows/build.yml,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/apple/glide_hud.swift,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/apple/voice.swift,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/dictation/test.wav,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/icons/providers/antigravity.svg,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/icons/providers/claude.svg,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/icons/providers/cursor.svg,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/icons/providers/devin.svg,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/icons/providers/hermes.svg,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/assets/icons/providers/pi.svg,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/app.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/backdrop.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/brand.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cli_bridge.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cli_bridge/agy.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cli_bridge/antigravity_eligibility.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cli_bridge/claude.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cli_bridge/fixtures/agy.jsonl,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cli_bridge/fixtures/claude.jsonl,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/config.rs,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/crew/chat_view.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/cu_windows_daemon.ps1,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/db.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/desktop.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/engine.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/glide.rs,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/glide_bench.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/glide_pill.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/glide_tests.rs,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/integrations.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/linux_voice.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/main.rs,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/memory.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/model_catalog.rs,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/pet_window.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/preview.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/preview_quiet.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/ram.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/theme.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/threads.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/tides.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/toolkit.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/update.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_chat.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_crew.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_extensions.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_glide.rs,Conflict,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_home.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_onboarding.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_pet.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_review.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_settings.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/view_sidebar.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/voice.rs,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/voice_engine.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/voice_install.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/voice_mac.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/voice_sherpa.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/src/wardrobe.rs,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,app/windows_acl.c,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,bench-results/dictation.json,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,bench-results/glidebench.json,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,docs/windows-checks.md,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/bench_dictation.py,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/build-deb.sh,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/build-desktop-deb.sh,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/check_acp.py,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/check_headless.sh,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/make-deb.py,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/test_windows_mcp.py,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,scripts/vouy_ade.py,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/builtins/commands.zig,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/builtins/mcp.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/cli/cli_ask.zig,"Both changed, auto-merged",Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/cli/cli_surface.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/config/startup_state.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/gateway/model_catalog.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/mcp/project_config.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/mcp_host/config_file.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/mcp_host/verbs.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/runner/woozlit/transport.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/shared/io.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/shared/offline.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/core/upgrade/auto_upgrade.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/desktop/windows.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/desktop/windows_uia.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/gateway/chat_completions.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/tools/web/fetch.zig,Branch only,Reconcile by feature,Pending
puppy/codex-fixes,28c9ca4,src/tools/web/search.zig,Branch only,Reconcile by feature,Pending
origin/glide-merge-5e3dfed,cc8660d,Cargo.lock,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/Cargo.toml,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/app.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/computer.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/crew.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/db.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/dictation.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/integrations.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/main.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/preview.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/theme.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/threads.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/tides.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/view_crew.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/view_extensions.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/view_glide.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/view_settings.rs,"Both changed, auto-merged",Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/view_sidebar.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/windows_dictation.rs,Conflict,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,app/src/windows_hud.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-bench/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-bench/src/main.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-capture/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-capture/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-control/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-control/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/command.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/phrase.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/streaming.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/timetravel.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/types.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-core/src/validator.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-driver/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-driver/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-harness/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-harness/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-native/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-native/build.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-native/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-openui/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-openui/src/ast.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-openui/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-openui/src/parser.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-openui/src/repair.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-perception/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-perception/src/cdp.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-perception/src/differ.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-perception/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-perception/src/mask.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-perception/src/ocr.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-shortcuts/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-shortcuts/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/src/byo.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/src/instabox.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/src/manager.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/src/router.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-spaces/src/vm.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-swarm/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-swarm/src/coordinator.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-swarm/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-swarm/src/locks.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-swarm/src/teammate.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-tools/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-tools/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-ui-model/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-ui-model/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/barge_in.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/catalog.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/lib.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/manager.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/stt.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/tts.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,crates/glide-voice/src/vad.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,daemon/vouy-daemon/Cargo.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,daemon/vouy-daemon/src/main.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,daemon/vouy-daemon/src/protocol.rs,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,docs/glide-master-plan.md,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,docs/glide-skydive-benchmark.json,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,docs/glide-skydive-benchmark.md,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,docs/glide-skydive-comparison.md,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/.gitignore,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/build.zig,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/include/glide_native_abi.h,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/src/capture.zig,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/src/ffi.zig,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/src/input.zig,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,native/glide-zig/src/pixel.zig,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,vm-templates/macos-arm64.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,vm-templates/omarchy-arch.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,vm-templates/ubuntu-24.04.toml,Branch only,Reference only,Pending
origin/glide-merge-5e3dfed,cc8660d,vm-templates/windows-11.toml,Branch only,Reference only,Pending
puppy/devin/nexi-s2-decision-model,8a931af,.github/workflows/build.yml,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,CHANGELOG.md,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,VOUY_GUIDE.md,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/Cargo.lock,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/Cargo.toml,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/ar.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/de.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/es.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/fa.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/fr.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/hi.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/id.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/it.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/ja.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/ko.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/nl.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/pl.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/pt-BR.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/ro.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/ru.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/sv.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/tr.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/uk.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/vi.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/zh-TW.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/assets/locales/zh.json,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/app.rs,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/brand.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/config.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/engine.rs,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/extras/retry.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/glide.rs,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/main.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/model_catalog.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/multimodal.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/nexi.rs,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/reload.rs,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/remote_server.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/session.rs,Conflict,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/ui/mod.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/ui/text_input.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/view_archive.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/view_chat.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/view_extensions.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/view_memory.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/view_provider.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,app/src/view_settings.rs,"Both changed, auto-merged",Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/Cargo.lock,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/Cargo.toml,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/README.md,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/src/lib.rs,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/src/main.rs,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/.rustc_info.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/CACHEDIR.TAG,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/.cargo-artifact-lock,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/.cargo-build-lock,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/.cargo-lock,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/fingerprint/dep-test-integration-test-parity,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/fingerprint/output-test-integration-test-parity,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/fingerprint/test-integration-test-parity,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/fingerprint/test-integration-test-parity.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/out/parity-1a854af2e1b2a89b,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/1a854af2e1b2a89b/out/parity-1a854af2e1b2a89b.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/fingerprint/dep-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/fingerprint/lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/fingerprint/lib-nexi_s2.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/fingerprint/output-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/out/libnexi_s2-37565faaaf259c8c.rlib,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/out/libnexi_s2-37565faaaf259c8c.rmeta,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/37565faaaf259c8c/out/nexi_s2-37565faaaf259c8c.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/fingerprint/bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/fingerprint/bin-nexi-s2.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/fingerprint/dep-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/fingerprint/output-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/out/nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/3913b725f11c4589/out/nexi_s2.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/fingerprint/dep-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/fingerprint/lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/fingerprint/lib-nexi_s2.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/fingerprint/output-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/out/libnexi_s2-5932dc0d7cabf79f.rlib,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/out/libnexi_s2-5932dc0d7cabf79f.rmeta,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/5932dc0d7cabf79f/out/nexi_s2-5932dc0d7cabf79f.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/fingerprint/dep-test-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/fingerprint/output-test-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/fingerprint/test-lib-nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/fingerprint/test-lib-nexi_s2.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/out/nexi_s2-6b94ea2ece0a965c,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/6b94ea2ece0a965c/out/nexi_s2-6b94ea2ece0a965c.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/fingerprint/dep-test-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/fingerprint/output-test-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/fingerprint/test-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/fingerprint/test-bin-nexi-s2.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/out/nexi_s2-ad0ebf7be6f18e6f,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/ad0ebf7be6f18e6f/out/nexi_s2-ad0ebf7be6f18e6f.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/fingerprint/bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/fingerprint/bin-nexi-s2.json,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/fingerprint/dep-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/fingerprint/invoked.timestamp,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/fingerprint/output-bin-nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/out/nexi_s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/build/nexi-s2/f39df23b0e774bdb/out/nexi_s2.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/libnexi_s2.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/libnexi_s2.rlib,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/nexi-s2,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/target/release/nexi-s2.d,Branch only,Exclude generated output,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/tests/parity.rs,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/tests/parity_fixtures.json,Branch only,Evaluate separately,Pending
puppy/devin/nexi-s2-decision-model,8a931af,nexi-s2/tests/test-model.bin,Branch only,Evaluate separately,Pending
Saved edits,a998245 + working copy,app/src/glide_pill.rs,Previous patch check clean,Apply once after fork changes,Pending
Saved edits,a998245 + working copy,app/src/pet_window.rs,Previous patch check clean,Apply once after fork changes,Pending
Saved edits,a998245 + working copy,app/src/view_pet.rs,Previous patch check clean,Apply once after fork changes,Pending
```

</details>

<a id="manifest"></a>
## Appendix B. Full archive manifest

The following CSV contains all 3,341 regular files. Paths are relative to source-archives. The digest is over unmodified file bytes. To restore the companion CSVs, copy each fenced CSV block including its header into a UTF-8 CSV file. Verify duplicate paths, file counts, size and SHA-256 after every import. Use Git blob content for remote verification to avoid checkout transformations.

<details>
<summary>Expand full source manifest as CSV (3,341 rows)</summary>

```csv
Archive,Original path,Relative path under source-archives,Bytes,SHA-256
aevora-source.zip,aevora-source/LICENSES/AGPL-3.0-or-later.txt,aevora-source/LICENSES/AGPL-3.0-or-later.txt,34811,911683c00ae7e21cd183480784299cc8e276ae239ea4bc09acf6d13b0154e9a2
aevora-source.zip,aevora-source/apps/aevora/.gitignore,aevora-source/apps/aevora/.gitignore,35,c32018de6cd069da00f0040c026d76e265f29c185e124ec6dd66cfdee2ae8669
aevora-source.zip,aevora-source/apps/aevora/Cargo.lock,aevora-source/apps/aevora/Cargo.lock,121962,d2d9caf2ef804efe832f2a2b779f1e0aaeb0974775816025b929399310a08eb9
aevora-source.zip,aevora-source/apps/aevora/Cargo.toml,aevora-source/apps/aevora/Cargo.toml,977,20489e00a4b105cb8448a1c3ae8aa828fd61117ed5b1127e7ef097490760e4cd
aevora-source.zip,aevora-source/apps/aevora/README.md,aevora-source/apps/aevora/README.md,3022,450ecf838e98cfd83eb991a28f3cd1240ffeab6c1870986d18fda3f469594110
aevora-source.zip,aevora-source/apps/aevora/THIRD_PARTY.md,aevora-source/apps/aevora/THIRD_PARTY.md,900,9800424797fc2406c318387f749759c53e8702cb4e0ea01e12d3b9fcfc501b19
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/Cargo.toml,aevora-source/apps/aevora/crates/bridge/Cargo.toml,317,aba32c2466cdc2dd05322d5646c8e6d928ec41369fd1e9c9baef10e413ee3cbc
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/activity.rs,aevora-source/apps/aevora/crates/bridge/src/activity.rs,3880,ff6efab4bc0f4fddbac330acb76b12a5c04e31555f8f105601c220d4c825e617
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/api.rs,aevora-source/apps/aevora/crates/bridge/src/api.rs,68859,23f0724f258fe2665ebfa11320563fcecb506ddbaca40cb664ea2cbf1bf1ce3a
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/cli.rs,aevora-source/apps/aevora/crates/bridge/src/cli.rs,23826,1f475e6199a8e79910b02e5dc9b435186c1e1d6dfd05d24ea2daacf9f5323403
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/connect.rs,aevora-source/apps/aevora/crates/bridge/src/connect.rs,19754,5062215fcc14d1b6fae65b240a31fc28d1acfd466627c747d9e09f46fcb93735
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/endpoint.rs,aevora-source/apps/aevora/crates/bridge/src/endpoint.rs,35674,c5fd15144026ba2fdaefdeedf87704c162196b996ba8e43181880e4d08ceb874
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/error.rs,aevora-source/apps/aevora/crates/bridge/src/error.rs,2324,56675a915fd9c55b3650c8f548631ed615c82a87a6eb3257d71e1ffa879bf587
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/fields.rs,aevora-source/apps/aevora/crates/bridge/src/fields.rs,9028,ce0964481381b0848cccf03ecb095baa39926db0d59b758dbeb6ec2eaa73108c
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/grants.rs,aevora-source/apps/aevora/crates/bridge/src/grants.rs,14086,8a576f77d25e0d9f49f5184b5b8aeccc985a781aab0c9926d275bb4904cd16fd
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/items.rs,aevora-source/apps/aevora/crates/bridge/src/items.rs,50945,6c575142bcc5ccbdb4f32de74f8f92b025ea77a8dffde5492f40878c192be723
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/lib.rs,aevora-source/apps/aevora/crates/bridge/src/lib.rs,640,274494b1d5e145e60b65a237198925caa4d61df6f0ef8693e2431a47ea7c4626
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/lines.rs,aevora-source/apps/aevora/crates/bridge/src/lines.rs,2511,eb513df2286dcc7659aaedd81eded35a2a03f1860f8cda242232d2f478b4c6d4
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/mcp.rs,aevora-source/apps/aevora/crates/bridge/src/mcp.rs,36729,67eb6c4ffe5132ac7bfbeb49ab1ca7028b1d6832b7c01bd1ec9afbc81d330071
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/ops.rs,aevora-source/apps/aevora/crates/bridge/src/ops.rs,86007,6cce2cbec5449f4fa232983ff476670e6701454295eaf7d181722fcdd4fedfcd
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/place.rs,aevora-source/apps/aevora/crates/bridge/src/place.rs,7473,2c738139ebfbbf144678d2188e4afe5b8c8945c06286e3bc3dd76787a5d921ce
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/replies.rs,aevora-source/apps/aevora/crates/bridge/src/replies.rs,5505,2e6b58eda5a9e02ed653bd8daa4f959e23907789e3bba13baec3a964b58933e1
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/testing.rs,aevora-source/apps/aevora/crates/bridge/src/testing.rs,3925,f54bcdc97f4452749f4d4de0ac53728c9a33bd8ffa166e93d4fabaed1a10297b
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/tools.rs,aevora-source/apps/aevora/crates/bridge/src/tools.rs,12144,021b6bfd0e00e4dd1f077c771a74a9a183c27c806ab1514afefda91d554dba8a
aevora-source.zip,aevora-source/apps/aevora/crates/bridge/src/view.rs,aevora-source/apps/aevora/crates/bridge/src/view.rs,35480,203607588bb23b7b7443d664ab4fa98c3223ae13f816077028a3e8160d6aa1fa
aevora-source.zip,aevora-source/apps/aevora/crates/core/Cargo.toml,aevora-source/apps/aevora/crates/core/Cargo.toml,477,1f3a8a825433961eb7622d715235179b801888aad90b0b89ab2f4bc78f27bc42
aevora-source.zip,aevora-source/apps/aevora/crates/core/examples/crash.rs,aevora-source/apps/aevora/crates/core/examples/crash.rs,8492,533bae97a926fbab72b3e2e689c50d5664e4846209c992d7b022fb2252285209
aevora-source.zip,aevora-source/apps/aevora/crates/core/examples/garden.rs,aevora-source/apps/aevora/crates/core/examples/garden.rs,14580,71e35084b4de10f7a11ae2bfbbe1eaef37c777a64144805b22d325a08261152c
aevora-source.zip,aevora-source/apps/aevora/crates/core/examples/seed.rs,aevora-source/apps/aevora/crates/core/examples/seed.rs,3071,eb80d9fe31644265ea05bbb8881b8d9e90b5ba8ffc7907802dd2167d0a6c8a25
aevora-source.zip,aevora-source/apps/aevora/crates/core/examples/speed.rs,aevora-source/apps/aevora/crates/core/examples/speed.rs,3391,a1be0a706ad339e9cacdd9baeb841b8a7a6ae4af41cb34a4c57aa6ba9839f12b
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/backup.rs,aevora-source/apps/aevora/crates/core/src/backup.rs,32355,5e307c9ac9faf18e7675237e633be2a95dc842c29e874e7949703457a86b752e
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/brand.rs,aevora-source/apps/aevora/crates/core/src/brand.rs,809,22e0b73b970af6f4f2e356e4a70bcf5598b96c8173248c03be44e9d85d30c5af
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/event.rs,aevora-source/apps/aevora/crates/core/src/calendar/event.rs,9174,6428b6ddca98d7d67d7c3f2c7dcfa0973e48b065af43011c0e9d53dc492280a0
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/ics.rs,aevora-source/apps/aevora/crates/core/src/calendar/ics.rs,34380,b93fcc1a55ea5f6c4faac7fda1f881d2f19b8ca63c3a23cad836bf12bd948d45
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/ics/read.rs,aevora-source/apps/aevora/crates/core/src/calendar/ics/read.rs,32561,bc79c16715ea385ac930e5f6a047c93a275694843e2d276d13ba0228f7215f87
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/ics/rule.rs,aevora-source/apps/aevora/crates/core/src/calendar/ics/rule.rs,8376,ed6a1ca4f94240f164a28e2666cb9d1eb83aaab12961db73d65c23ef25239466
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/ics/write.rs,aevora-source/apps/aevora/crates/core/src/calendar/ics/write.rs,6277,ede3cbbba6f2257419cded8ac6036c99fe0a8aebcdaa80391f14c902837eef68
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/ics/zones.rs,aevora-source/apps/aevora/crates/core/src/calendar/ics/zones.rs,14325,8fa80fe21c6050ef14996a55a336b6ae31ff49e12b682afe3eb5fa0c781b326f
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/mod.rs,aevora-source/apps/aevora/crates/core/src/calendar/mod.rs,170,96c1720dcf809265912a51ffa1129c6ea6ebe2674d3887e6663ae3b834fe8b32
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/calendar/recur.rs,aevora-source/apps/aevora/crates/core/src/calendar/recur.rs,75888,dc81d92ed1f0fb7b920d591e32cf19b0b4f8ca4b3b77249c3e440a09596680e7
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/board.rs,aevora-source/apps/aevora/crates/core/src/canvas/board.rs,50837,9fa063a42f11ba6b5c0b4e6e706cbc1661215e660f4a2268ba9890f31a8ccb08
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/layout.rs,aevora-source/apps/aevora/crates/core/src/canvas/layout.rs,65638,68a0e8b64fe87433ad541828f72704f54c48fb30a49fb4c1bd2e452fa83b5d9e
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/mind.rs,aevora-source/apps/aevora/crates/core/src/canvas/mind.rs,74159,53bc5824725d382953d40a136333b95ded718a845e6924a8e45db62afc99b124
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/mod.rs,aevora-source/apps/aevora/crates/core/src/canvas/mod.rs,617,9c32d4bae31f1583b0383cd56f25a79a40de64798937abcb1ed64611e9ad803f
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/model.rs,aevora-source/apps/aevora/crates/core/src/canvas/model.rs,15942,d93ded623702635077d63f9e7a7b8acaace00726060d5ebd2e90afb4e9f17195
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/route.rs,aevora-source/apps/aevora/crates/core/src/canvas/route.rs,23731,8ce3aed69b3bb79512f3008ee7be4a3cc850ce12782c3261d85ac5c0efa7a67e
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/shelf.rs,aevora-source/apps/aevora/crates/core/src/canvas/shelf.rs,34921,b4c413edc6daf0c673bcedf7b1f950acc5169b70b32b561ea84a843b943203fd
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/svg.rs,aevora-source/apps/aevora/crates/core/src/canvas/svg.rs,50745,08f5a17afe9b2ff9f5a8fae638332f05b6f2450df586d5451d253aaee2524b10
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/canvas/vouyboard.rs,aevora-source/apps/aevora/crates/core/src/canvas/vouyboard.rs,73842,04306288a962a2dbee0225c4d132285a38bbd38f202766a18eb765c83f7f0d52
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/clock.rs,aevora-source/apps/aevora/crates/core/src/clock.rs,4612,26f69abf9353f966060d6b4c6121497777d76175ee8cb9879c8905e17362c9af
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/config.rs,aevora-source/apps/aevora/crates/core/src/config.rs,7099,4c99282d658f23751da97bad2f3136a8979820844e0fa12d2ddd8dc6b2fc676f
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/entity.rs,aevora-source/apps/aevora/crates/core/src/entity.rs,1382,e527dc587102e48e686d8b84dd8339bfd06b561b0f154203dbb81f87965b9629
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/frontmatter.rs,aevora-source/apps/aevora/crates/core/src/frontmatter.rs,8546,d4710dca9d063fc90489b7f27a5ec024b46d43b1b7f16baf3b1c1747c5371571
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/fsx.rs,aevora-source/apps/aevora/crates/core/src/fsx.rs,12216,bab5983f64951f9e9b0d2b7e0a03330dda1173f0307f3c1891db67c775fbcf05
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/history.rs,aevora-source/apps/aevora/crates/core/src/history.rs,32907,739d693c0251f6a6feae2d34886073f9835ff5801a3fee8af1fae505a2f7175b
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/history/diff.rs,aevora-source/apps/aevora/crates/core/src/history/diff.rs,9662,505127b5daa44d967691f0bc8609993f5044f10549a3688044f0dac8090367c9
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/id.rs,aevora-source/apps/aevora/crates/core/src/id.rs,3072,6d09cd5dd0854efd792f41795bcbc85a20745b4f802787eabcb5f9de8bb37301
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/import.rs,aevora-source/apps/aevora/crates/core/src/import.rs,50359,20ba5ffa6f6beddb677184ccd7cb7b88b0999909d7a670b180da42cc062cdc9c
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/import/attachments.rs,aevora-source/apps/aevora/crates/core/src/import/attachments.rs,16120,590453df43a9f89b671aa9d036b1f8af0c043c76f709dcff3070347576c59da0
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/import/canvas.rs,aevora-source/apps/aevora/crates/core/src/import/canvas.rs,14612,da66de4633703121e04e3612033aaa76ab0671c54e5adb5d3f9b0f36019c6b18
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/import/export.rs,aevora-source/apps/aevora/crates/core/src/import/export.rs,20915,8bd0b789868909c2bdbd1e18b6f6576261a6e774c97b4e66adf80f168602cfcc
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/import/links.rs,aevora-source/apps/aevora/crates/core/src/import/links.rs,11381,1cb5dab59321e0e4ce2a86df17a581b55e76c952fd22c71fb60dff5fc70b0ebf
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/lib.rs,aevora-source/apps/aevora/crates/core/src/lib.rs,422,91eaea0b07790476335126ac15a5be1279e468771ebf9b2e40de913a1dff0897
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/markdown.rs,aevora-source/apps/aevora/crates/core/src/markdown.rs,16005,20adffd530057c443261050e4f069aef0feba49b05c29827c9f9173ec749d83c
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/pages.rs,aevora-source/apps/aevora/crates/core/src/pages.rs,40875,2fc8f5a98dcfd2ec5135a3ac26e8e27c87c00d411f3e87f2b4db6d22647e9bb5
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/projects.rs,aevora-source/apps/aevora/crates/core/src/projects.rs,4796,52abe549adb12a284dc6d7b27ccb374a22c74646c13e48a6c627e7bb339ea050
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/search.rs,aevora-source/apps/aevora/crates/core/src/search.rs,73332,e6c8f88abbc59e0970ac6e6f868c36a83667becb13a09618f1fb8f94272a7aee
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/store.rs,aevora-source/apps/aevora/crates/core/src/store.rs,38525,240505b24acefc19c84459453a0ee18f4b57630a8f48f83f78102108770206e2
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/tasks.rs,aevora-source/apps/aevora/crates/core/src/tasks.rs,17846,81e07e3810503593709602818cacc1f38a39bde20bff6a56bdd9369ca08826d6
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/tasks/quick.rs,aevora-source/apps/aevora/crates/core/src/tasks/quick.rs,23560,5078794546cb9af3957108b4bcb56095ec76d1dec677d01ba14f76feafcaae47
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/time.rs,aevora-source/apps/aevora/crates/core/src/time.rs,2459,a188e6bbbece739d0f9a461032d3ff2ec4223b21eba020127e064da870eb0855
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/trash.rs,aevora-source/apps/aevora/crates/core/src/trash.rs,10834,6d672b00b79502f5bfa5ec3f912ddaa5f9d903a1f470d3fb4c6b5c53312e5d54
aevora-source.zip,aevora-source/apps/aevora/crates/core/src/workspace.rs,aevora-source/apps/aevora/crates/core/src/workspace.rs,90591,030acff8d7aab666e05307c1a71eef2e06ac5c96b4b30cfcdbb9a24658012f20
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/Cargo.toml,aevora-source/apps/aevora/crates/desktop/Cargo.toml,835,35ca48d73fdaf1430f7b4d2ae0bd45b5029f6c63efb0362504b08b452d529396
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/fonts/Geist-Medium.ttf,aevora-source/apps/aevora/crates/desktop/assets/fonts/Geist-Medium.ttf,127660,a611cc6c46d5d4276a0a48eaa74515770ef05370ed532110a3e555e1840fdc05
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/fonts/Geist-Regular.ttf,aevora-source/apps/aevora/crates/desktop/assets/fonts/Geist-Regular.ttf,126048,bcfc822b25d278866568521de92385dc99b40bd2c3e99db954683d54bf600e70
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/fonts/Geist-SemiBold.ttf,aevora-source/apps/aevora/crates/desktop/assets/fonts/Geist-SemiBold.ttf,127872,a79334bea16e53922ead1025dc56417df7a01870f07727189f85c57a7ecd8fd1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/fonts/GeistMono-Regular.ttf,aevora-source/apps/aevora/crates/desktop/assets/fonts/GeistMono-Regular.ttf,148516,73abdbd4a4ec5fbe687fe01a6dd4e6113d8586cf70fa8b1649c954241db5a880
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icon-256.png,aevora-source/apps/aevora/crates/desktop/assets/icon-256.png,11298,eab91f58e5368df9023737164a30b5862c362685d286bcb46d64a8c148141373
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/agent.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/agent.svg,488,6814ce0b43e18cd334d663c7cb91160534d6c4af25a8cf41d03bae501011bfd6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/align-bottom.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/align-bottom.svg,629,6ea92b0a1544ec849d134f0f3aa993ecb6d376c1a5f4e2b6d2012f4d1a4c65a6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/align-center.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/align-center.svg,633,b245f3dbd264cfefe9926eaa866b75295eacb1f20a0e1b75024ffaf264db1160
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/align-left.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/align-left.svg,627,32267bddae4b524516a38c90edc27ddd48e32ea7fc7f8b08f645f9706f254267
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/align-middle.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/align-middle.svg,649,e08895f2bd0533ab60850a31d8d0335139f5b9b0557689a294020ff194acda7a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/align-right.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/align-right.svg,622,4528ec36b276df4e6e78c10d4c5bfefe7e04c94be2c448a299c16c479c55a6f9
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/align-top.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/align-top.svg,623,6944614f2d35d8e9eb266d3b18815da64d7e76582689b7818d9c322abc9f5260
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/archive.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/archive.svg,766,617c92a775f7202e8530bc41d8f98bf400a686358f54f401b28b370f619f7787
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-down.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-down.svg,221,fc52f8d1427037861620a7cc8cd45b9b371f2e439d88079e9ac48f8f31fda115
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-left.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-left.svg,219,d790af2c837fbda60d24f9b975e14f4ecac705e396f8a14c07bd3bd28cd5bbb6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-right.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-right.svg,214,030a64737dad5af44e6c7ba4c084fbc20833a8b70818154f7779a8a7c37863da
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-up.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/arrow-up.svg,215,786b01f12af79d413113e728db61d2920c9d4ccdd013762379d1f441da323df7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/back.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/back.svg,574,449d129a3c25790904488690a7cc1b90a347eb2224341df46a7da9a2f6f17f56
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/bell.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/bell.svg,380,858a936758b741b790c613e9e99b9675c65516d66a1f781fff5ece727500f251
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/board.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/board.svg,466,33a0b2470133078ec8f7546e64b5ad5b1dd745b274eccbf8ffcabbf8e18a0b04
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/bold.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/bold.svg,434,e649279325cc75fdd8993a622d0b41a31332ff7ba30750944dc2d8fa0f7301e2
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/bulb.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/bulb.svg,363,5a60b177ff78ac9feb346c0e4add722c30a72fabba6188db40bb224378e2106b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/calendar.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/calendar.svg,670,56dcb702146160db33d6038c43345ded4d3cf3552431880b2f7c90f34f80e4bf
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/canvas.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/canvas.svg,819,b6b349349dc3d461227828c9f06401a4c4752bf11d629aa7036248dc37484f50
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/card.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/card.svg,489,d92ba93b1758414f004b60b053c0b99571335ef9445703b08a97957c23a61ba2
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/cards.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/cards.svg,1227,1d844e4d53c5f4dd3bdbd05ab2b01407523415358b50fea60283516f5b84cdb4
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/check.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/check.svg,199,ece6fd3fdb583ad6906699d3ee7448ce57612214c6799ae6e79783c8f39d9fec
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/checklist.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/checklist.svg,307,6d1ed96302df2f58ba383ed855e64e39d6126167c90b7440cc1d21edc9489f75
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-down.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-down.svg,237,b60e9d9d72c7db8f569e1abafa7bd011f0c40e49169179e0530f314ade3f95ac
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-left.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-left.svg,193,0f3a9365304e129f3eeaa644df3b7b75e78f1e36b0ef8b14cdc309e234068959
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-right.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-right.svg,237,a6ac68c1813403e577cfc1a8f55514491cdeaed51bb8af35e0f5bb2ddfec89f7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-up.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/chevron-up.svg,206,1f6aa5f76695981a80086adbf8154dab1152c94149963ae0b91c67f6b428766a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/clock.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/clock.svg,229,d7a2ff6062c0d5621b44401dffd8fcea4d8cb2b0dba803708ba356b836e9f783
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/close.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/close.svg,207,2ec23ae5cdf1834eeeb48ab0a5f25ef95c1f8ed61ba86e0be7740f34c530f8cd
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/code-block.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/code-block.svg,542,7c9b5b070e684ffc5c9892a159fb8bc4789cae276490406fd56d188c206f486d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/code.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/code.svg,353,4829479ee8e5c4109b07a83d1ab8f4a2b9489c024876b5562ba462e8651db698
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/collapse.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/collapse.svg,234,49a1099557e4d2d58fdaf41041eced39702c4a19cf82b67fcc6d5800df08195d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/connector.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/connector.svg,328,d50fa19bfd604b6b2cebce8e117f3b0ae83782d6dfafe987e266e87ba0c356fc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/copy.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/copy.svg,586,528ccd364c8d07b5fea2f71ee87a3d3707e9a3ecea422aa78f0ed99ed5dd21e1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/cut.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/cut.svg,296,7ac0f7db61f6037f0994c3a3f4d7dc40254ba4fa2e1c1cfd3d58e9d554f5939c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/database.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/database.svg,406,f72628d09d57dc697992d59e1e169cbaf644017a2da3147dc88f75d2f4fa57e0
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/diamond.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/diamond.svg,505,c45ec98e114e08ce6b93a1646907076d4bff73fd17b9d84a230db9244ee1714e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/distribute-h.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/distribute-h.svg,655,cca9d5866c5c3532d88c39e990ea47d7ab13d86e773aa66edf469badc7544f24
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/distribute-v.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/distribute-v.svg,656,3e1c8f97373dcd0408d656f72ede3d7363d6abdf8abaaa39d367575ac3a5a7cc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/documents.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/documents.svg,554,cf360bbb3daa903baa3b023664e0adee19c219a6e7f417e076ecfe6f137b9efe
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/done.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/done.svg,291,3f34eaa602835653904f305529b4f5468ff29c9f1d2ce92125316cdeba84848b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/drag.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/drag.svg,375,0de74e399e6daacc2963e44840cfd2832ca9d666a155b1a388a03e1f4a0aa420
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/duplicate.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/duplicate.svg,414,c0162665db3d21a69f126223fc73774d3777e38ccc6a3dd3f2796ab0d55734e5
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/edit.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/edit.svg,445,1820fc103bee70d08836c201e554b5911d10105b05224f294c8c12777906eb77
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/eraser.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/eraser.svg,487,5b86dcb2cdb47fe79aa13554c3d18e1b1f38d4aa2af34cf7d3654c5adf42a0e3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/evening.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/evening.svg,360,d31ce172c8358509ea47a950f9b2a5d4251f93a01b21c5c4f7ffefdcaac75e3c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/expand.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/expand.svg,234,1310f804cef9b1cbad5fecdb84922a51a8716182aa954f1a7f1730c858aa6666
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/export.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/export.svg,802,91dc138a19ccf7ba4b980fca7b3ff376f17ff11a1327470f0f50adb20dc69807
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/external.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/external.svg,445,db7c58103913d1a1b2ca1eb2fa7de50ebec2b272c6c6b2918cb2a64cfc1b80d8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/eye-off.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/eye-off.svg,586,fe3e0073ec6d63b533c5c7ad4fec0f3ebdcbb1f184a153fcfe3a9e32f909e52e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/eye.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/eye.svg,418,e1c39826eaa28a73b7554ebe3485e5aa326eee0bc44febc0acb17c8825d08d57
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/filter.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/filter.svg,602,5f88f232a11d1a30240f77df4b3b2b857caa32ad3c3e5ac691e3ea99c14dd384
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/fit.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/fit.svg,496,6d5fcbcfac15030a7a1136595d01966d1c6221636b26f15b018b413493aaea2b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/flag.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/flag.svg,485,ea36a0542e06eb758e7cf0b53262caea4328ee082fc263f2ae29fcc6020da87c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/folder-add.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/folder-add.svg,726,0f9885faed0090925918e75181af8ee2d9824b6871552200f8f90530ddcd45df
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/folder-open.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/folder-open.svg,696,3e87f454e561b4c5ae3751d1ecbc4d3f0d4c34b5edf38feadf573d9f8c3aecc7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/folder.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/folder.svg,577,9f5b81307b467b1b265657e5d017bb850c923aa8438c03ec54de721dfc4f32a3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/frame.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/frame.svg,923,724bd714f62f4903beeed0543d21fe82d5408cd7f4e9637e8b4d1ca73b53e4b3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/front.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/front.svg,648,17e648a9e4b72b240b0dfa0a04b1398b9d16377b1a76945b0d1eadee02413720
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/globe.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/globe.svg,320,8cca7d18280c4e2ec2c619e91c4f610819713e9c7a32f32498571d877f9ded88
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/grid.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/grid.svg,209,1357e6d4f233c823e86b37c77e5745dcef8fa25d19a85eb3afe8757fb3a3d3e8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/group.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/group.svg,923,724bd714f62f4903beeed0543d21fe82d5408cd7f4e9637e8b4d1ca73b53e4b3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/hand.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/hand.svg,491,10141ba397a9f65e8c24ff0254938fb7e14108a26843e80799af88633ce0985a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/heading.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/heading.svg,202,4684fc1e5c76ea5afa11c896847a15bd16874af1ffcbfd1c846523f090c9f174
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/history.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/history.svg,433,615e16150b0f8147c0f6e17f3a5179000064e7c694630930fdfb7832c6ffc947
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/home.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/home.svg,806,391ddbfc0751d40ef9e6379553474f099f1857b76fc14b678d7ee8d24f58a815
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/image.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/image.svg,471,0f5389d6410475bb99f4d1a76237c4f74dfa05c116a13c624d5f4dde3b4f3bca
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/import.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/import.svg,549,6c0f78c530d72ba2f9ac11825641c99a42343c4dad55b173ee981b069592f41d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/inbox.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/inbox.svg,532,27e863e688f25a814c05be58e1fcc6dcd4f8b072abb352b709e81a76045a8805
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/info.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/info.svg,282,85fe7846ade30fed80569180d1681c36b058ead247173b02e3ff0676d5440bff
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/inspector.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/inspector.svg,559,aa6e3f3c159efd32be02806de77e2dac29f3e610c13966ff34aec476c0894799
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/italic.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/italic.svg,179,d5ed2a3434c4b913928f24e21be15262e8c20542316dddf96aabeba94402f32e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/journal.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/journal.svg,427,c6e16242d06fbf033207bacb74602a6ce012991ff476b97b7b92181e1516ff8a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/keyboard.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/keyboard.svg,575,e1888b93833b28edcba65c07f626322f494401f91a9fa119ab64df6546bf9b34
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/link.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/link.svg,408,3f10efce2aa53b3df42c2bc2282b97917415e63fd34c672c1802fdcefef0b5ca
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/list.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/list.svg,392,f74259efd16f2dd2918ff0db02cdf72005b8d067e83d6f7eb6399e15c1b0af25
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/location.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/location.svg,380,6c2adc725f58cfc96fcdfe2ad0a640740719029021a9e07db30a62c9b8ba5fc9
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/lock.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/lock.svg,586,6ca6231ffe09ba2f93320ac39cf4055343da3ca7d07cc16db7a8c1fc74b85b6b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/matrix.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/matrix.svg,1319,2fcd15517dae8f838da27b89768a74cb46307c85854200299d4e16ead4885809
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/maximize.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/maximize.svg,327,9405f163a948952328e30b14ecf0add36bd568f28499868a3172cb5176f9996c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/mindmap.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/mindmap.svg,345,852bebcaa18a959811720ab3f3a3e3009a58055590894375dc3c30622be0476a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/minimap.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/minimap.svg,677,ab218370da0a49a9028d944727c0a7f24f652b458f2fb79297ea4b2596e8b243
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/minimize.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/minimize.svg,187,6fc842773a32ff8f3da40ef1ef4d20542ec22afddd1e75b9d86cb326baa9bd28
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/minus.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/minus.svg,187,6fc842773a32ff8f3da40ef1ef4d20542ec22afddd1e75b9d86cb326baa9bd28
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/moon.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/moon.svg,314,2dea7a53b2ec6dff47ebd9d72da3f0dd6e93e164259ed3bc9022578e51b5f84b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/more.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/more.svg,311,836623e69450e4a51bfe8b1228fa188324d1d97029b3832742bf01f337a1e984
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/notes.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/notes.svg,392,0e2e5f0d62992c2e1387c5a76426b836cadf626c5d3ab5013f9bc6f03568ff0d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/numbers.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/numbers.svg,513,945f6e075d11bf458fe1a34a7dc182453cb9f78e58ab2a3096634e0daf0f2761
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/palette.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/palette.svg,355,560d3b330239a0d5f74b4cd154dd742331672ea2bcd87a523a0b31b7d279df74
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/paste.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/paste.svg,540,6d92011cf29ab4147867f0eef5824816578a9c340fa03fee2640fe3fd6244ec6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/pause.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/pause.svg,216,5a95710d8c5ed2151608c492d67415fd3ad72b1b3c6aea1a780fd88d9c236d4a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/pen.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/pen.svg,522,d6efa8d14206006ba59d3803a41cb56869d36bfdb2f7b04bed6e6dac6b728266
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/pin-off.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/pin-off.svg,906,ab2d80d507d21864a08fe6caaaf1ad18234a45fb474b624a1b96141047ba40d4
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/pin.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/pin.svg,1006,83885393c81d49011d798f192a2248dd954fd4554516b918ee733e21dcdca587
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/play.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/play.svg,177,dd19589543262f59d62a1013e31e6d1412eec6fb50eec9fc91bda5995cfea310
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/plug.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/plug.svg,799,fca1ea62dc3b1bc206c597733eaba2aa3ac0302b357a347b75e943dde5553666
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/plus.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/plus.svg,195,76d13d06cbd5bf2727c51cbfd58ffb07d3886f37703149282e81b798b13dfdc2
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/projects.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/projects.svg,577,9f5b81307b467b1b265657e5d017bb850c923aa8438c03ec54de721dfc4f32a3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/quote.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/quote.svg,598,4e768400f70714af019867d2eb8ea22b9e07a539a318ed4446dea9641e71eaed
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/redo.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/redo.svg,330,0d8c8c3e167e9872bf9c1d2eabdb40e37fc09abdcfe900cb71ed34b462b4b1e5
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/repeat.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/repeat.svg,430,0773e44fad3b8a7bffd444ab701c7ce364c0e427b2340ae6b10fd0bb41c3c98d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/restore.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/restore.svg,713,6ff536b5838c12856a8d55ee8502cdb29b0e1ce95af41652489a00e149a16719
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/search.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/search.svg,225,da77f7fde2f0cdab72a293c6171037ace08b264c87c7725e9295510a0621792d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/select.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/select.svg,437,24988beb9b989ac9c9d7e113f04425e947c3213b6771de96c63babebb790f9fe
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/settings.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/settings.svg,431,e9ea3bea937fa7c834ced108986279abe970702f923ddb8d6047c47cfa62d481
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/shape.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/shape.svg,327,9405f163a948952328e30b14ecf0add36bd568f28499868a3172cb5176f9996c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/sidebar.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/sidebar.svg,557,55b49b8c7d719472d9d654d70793afbd3ce172064d2af041b99a79bc8935d532
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/sliders.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/sliders.svg,281,3b815bd566b507c72c0d8c08ac999776cd77b7d98b5da45080f6e65350fc6afe
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/slides.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/slides.svg,482,dbfbb638eb57046733731bb50440f1024fe7b32ef51486afdce5164c41694888
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/snap.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/snap.svg,404,abe5d105180a0670dfaaf48b398a29952a0e5d3b6662b1603d55a85ba3ab3f1e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/someday.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/someday.svg,337,408bdeedee071a940ae41f52914272968721bdedb380221b150458cd00786849
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/sort.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/sort.svg,354,c55e331df4b34c07af6f8bb5e5e8fd03af09bd9067df1a02fc2ab3d2c799d18b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/star.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/star.svg,955,2d36ad303c8912534296622bf3783f4b8075cc04762f65ca6b28d46865135047
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/sticky.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/sticky.svg,527,bc90248cca54b69c0b98a1cf08abd2aa37c3ab03626eeb485cde7d2ce880f411
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/stop.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/stop.svg,136,dd6d63e5e8f32fb34af59d3601738cf4ed862a8e32b060bed7a0d9fb77475445
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/strike.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/strike.svg,365,a46c0614017c497ea26cbfbe79c51e301224b2724ad82e21098d36cedef455f7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/subtask.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/subtask.svg,254,24273c64215a0a40a7d901f0455d8c2e737c882176dd10d5e67fe933d3490998
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/sun.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/sun.svg,338,2aa329345e2909e790bf1942eeac65fc117186f24ff69d6b7c25248736bd0db2
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/table.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/table.svg,393,4daeee44b0128da06e4cb6194b69031a3841ff6a0b611c2363b9e791fbd7d74a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/tag.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/tag.svg,540,88994330d9618d9c14f5c2d192db967f20174a99085ff04ebcacfe4f8e1ba885
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/tasks.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/tasks.svg,413,df80d5dc0bd18440ae8f6f8c903e9916615da1e6f0c0d4d80a7a49125c4d3c56
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/text-center.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/text-center.svg,207,f253308dcd2946beafb82365f8c18aa20aeafe9b23a212ce0ca64a044cc978dc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/text-left.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/text-left.svg,207,15d20b5ab245aa7b9767ea76a37d77da495de1791eca1feec08d46108953a985
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/text-right.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/text-right.svg,208,b8782b442c1e3d6a7134cb78a6364f334b634d2829e43ccc9164e38fc6e973a7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/text.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/text.svg,543,b3923dc4df623e64b7146558026dcfe3ee3d6c26056ded2306ef77f96c1f8ff4
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/tidy.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/tidy.svg,1183,4fee7d156089e58fea5346a016abf6ffc6e1340730b38b70f7aa7ef0e8bb94a6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/timer.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/timer.svg,290,acb806d8e127da16ac876931b112fef48248bc7e773841afb4553b641fe24edd
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/today.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/today.svg,769,a4f64c183ce2c0ada3829a1ad4c275415d5249817c9d811a1d3daab426a7cd25
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/trash.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/trash.svg,729,0bcd322cb62527b79c054c0494c826da3e7f437a0416633f84d5e06c195e9c50
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/undo.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/undo.svg,289,c6658515f96bdfc0fe87d03d887ba5143bfecd359cabf6f8e146d0d3a4d1b975
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/ungroup.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/ungroup.svg,894,7277e066c2fb10c026586af2ede1c460d0414641fe98f552d2ae2129402d14ea
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/unlock.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/unlock.svg,639,4117489463d14d1647432c3dc3d61390f4daaf75a7f88275488503030c36a65d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/upcoming.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/upcoming.svg,447,68d83a2022e64553789ab9fde91c4ada4c7963f3fc64c8463273bb4a6fe298e3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/user.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/user.svg,302,d4785c9e13fd22ea4b50d2806002f210584644baab316ee5f16ccd3d80861537
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/warning.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/warning.svg,470,1a85840917b7d91e768a4446741da108397b62433bb7e6995f4c798d99ca568b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/week.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/week.svg,428,e0476122400ae97bfdf1bca1e960163b9485ef1fae7715cfc29641dc572f7c82
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/zoom-in.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/zoom-in.svg,371,235088028306efa70206cd8eb319b13b58828dae6e544e47d7477376aca6c9ea
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/icons/zoom-out.svg,aevora-source/apps/aevora/crates/desktop/assets/icons/zoom-out.svg,347,bc499c56c51243a26f7a3242fe093f0a069da6f6c4ed0ff8e77e22b928fedac1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/licenses/geist-OFL.txt,aevora-source/apps/aevora/crates/desktop/assets/licenses/geist-OFL.txt,4368,930853ee1daa68554d9e35c8a9175affb74f699fad9a5da6ee5ebe76379d9137
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/licenses/hugeicons-MIT.txt,aevora-source/apps/aevora/crates/desktop/assets/licenses/hugeicons-MIT.txt,1241,4717d659eb3285641e95573239b848ac5bba0ba2a57ed938a8ed78fdc8be1d5c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/assets/vouy-guide.md,aevora-source/apps/aevora/crates/desktop/assets/vouy-guide.md,2603,635e099644a4ec33a0cfe2a376ba23766bf972fdba5e405e5c3f354126fef349
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/build.rs,aevora-source/apps/aevora/crates/desktop/build.rs,5215,ba290188379fd71a77e373262e8aa37e5282fc4b65e1eea096eac7e72717fd4c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent.rs,aevora-source/apps/aevora/crates/desktop/src/agent.rs,26795,6c183198cb2054a527aef10fe7e768bf69e3bfb52c33b4bd614dbd0a45d9d0b7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/card.rs,aevora-source/apps/aevora/crates/desktop/src/agent/card.rs,11288,c7b0b765ee823738cc5c7beac234a4741465f931f0aaf8c65b7bd53bc7765466
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/guide.rs,aevora-source/apps/aevora/crates/desktop/src/agent/guide.rs,5108,cbc622390af3cbb01c9e565e6595cf1824ff03faa33d0400c43cfe045e8610c5
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/news.rs,aevora-source/apps/aevora/crates/desktop/src/agent/news.rs,8439,02dd7cbfe066bfd15affb436a5a4d77ef06952ff58580e56efaf4bac65bf729e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/records.rs,aevora-source/apps/aevora/crates/desktop/src/agent/records.rs,4413,d1c32cb7030ae29be662258ef43ef0c54cef8ea680c1be0e7fd063276cd073ca
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/runs.rs,aevora-source/apps/aevora/crates/desktop/src/agent/runs.rs,7371,a395db61ee83ae7d5a7497dd0c4f1942a0214196828f2615ee621409f6c084e5
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/tests.rs,aevora-source/apps/aevora/crates/desktop/src/agent/tests.rs,46984,cd0d7c647c2efeb6d8065b23f1a67ff2b60ab75d27aa17b8f18eaf96d294b489
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/agent/vouy.rs,aevora-source/apps/aevora/crates/desktop/src/agent/vouy.rs,9280,10b8b870d5af08b6cf60b1320b91cb3848ad249acc5ca7f363ccd256d1f5c6e3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/app.rs,aevora-source/apps/aevora/crates/desktop/src/app.rs,47897,f8610f47f7d0f8417867583cf114a3acb35af4fc526b94f0696bdf91fd3912d4
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/brand.rs,aevora-source/apps/aevora/crates/desktop/src/brand.rs,1045,b1b8053bc91111d7fa1f99aa336391c80fb519ebf12eccb72e8be568b828bdc8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/capture.rs,aevora-source/apps/aevora/crates/desktop/src/capture.rs,15936,d63292c4d48f1205203dea8e48b29030059e6fc85dd403b878a42425ef4b5aac
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/chrome.rs,aevora-source/apps/aevora/crates/desktop/src/chrome.rs,5493,bad1beaa0f55dee44f46c0e062f6d535a66c7a14d33c3b0846056b5eb90961e3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/commands.rs,aevora-source/apps/aevora/crates/desktop/src/commands.rs,7370,9232e21e0459fc1dc29bfe428d050a4a8d0e7dc03e50c26c4353454666ce53b2
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/favorites.rs,aevora-source/apps/aevora/crates/desktop/src/favorites.rs,2973,8f878573909fc88346961a85965b50107a7cd96848c79cfae92a6b05412b4bd8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/files.rs,aevora-source/apps/aevora/crates/desktop/src/files.rs,6580,f6d9c00aed338b777553f0e5235ca7ca719387c7b8f58a7298049d93e7a8c2c6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/fonts.rs,aevora-source/apps/aevora/crates/desktop/src/fonts.rs,2334,9d0246798acfefd08ed4c6ea3b23477834ea1290c7ae79d055fae24d1b654b77
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/icon_table.rs,aevora-source/apps/aevora/crates/desktop/src/icon_table.rs,8482,48da47d8e98094464d2de7620c134c6eb5875261c295a7445304ed21547b18d0
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/icons.rs,aevora-source/apps/aevora/crates/desktop/src/icons.rs,3937,18d684f2894b16a9ad1f2d7d90b9f89003f9007004121714d5d351bf7888740b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/back.rs,aevora-source/apps/aevora/crates/desktop/src/kit/back.rs,2450,9d14f6eebb7bf1a16580127f2840fc75db847c8a6c3dc4411c6370556000691c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/button.rs,aevora-source/apps/aevora/crates/desktop/src/kit/button.rs,17648,09fe152062fb0e40118dfd65bbe6f3b07d91d28c74b8b4189df312561606b6a1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/check.rs,aevora-source/apps/aevora/crates/desktop/src/kit/check.rs,3267,1be211db7562a7dcbb5a3cd94fe81a574c972b708b87ebb01a62032945f03744
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/chips.rs,aevora-source/apps/aevora/crates/desktop/src/kit/chips.rs,4775,00c2eef65846740a264e28673b100bbbb1f9436a11575447021055f971ae6449
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/date.rs,aevora-source/apps/aevora/crates/desktop/src/kit/date.rs,24530,e966e06d54e6939a24601966061c2a4beb040b15878eb29863b951c5baeb55e6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/dialog.rs,aevora-source/apps/aevora/crates/desktop/src/kit/dialog.rs,5448,c932c5756d03d7c3741cc793ef26f7a2238c0674348bdb9ebde6a73ba68fe416
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/drag.rs,aevora-source/apps/aevora/crates/desktop/src/kit/drag.rs,7905,ed1737fd63b4d8322d810c4e0c029b8197b559b400cc3c86b4992617d957d76a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/fade.rs,aevora-source/apps/aevora/crates/desktop/src/kit/fade.rs,3149,6f813912a43f141499c802e435b8dec2487a8c644f72a6d5e95e36441ba3e976
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/field.rs,aevora-source/apps/aevora/crates/desktop/src/kit/field.rs,10508,9722a9d814d8ba56f08ecf9412ff951b627c8166ea69afb2afb5a9d08a1a1bec
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/keycap.rs,aevora-source/apps/aevora/crates/desktop/src/kit/keycap.rs,1846,b3470a9f5e74b3565a9dfa0b43b64e578bad66e3188ab06e51e415c79a6025ba
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/layout.rs,aevora-source/apps/aevora/crates/desktop/src/kit/layout.rs,26891,23f3da62643ef70c8f618a5551e7873354ff0bdfdaf535ce7b5816e2550593ac
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/menu.rs,aevora-source/apps/aevora/crates/desktop/src/kit/menu.rs,17193,22e754816a2e3f8e8804f8c9a22309658f63fd297077f27106e6dff3752d843f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/mod.rs,aevora-source/apps/aevora/crates/desktop/src/kit/mod.rs,7791,c83e70f3a8fee1c86e56ad87d8e4301e9ec2f201408cbcfb6dc2c514d3cf1fa6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/month.rs,aevora-source/apps/aevora/crates/desktop/src/kit/month.rs,10001,08e20b951ebdefea073f29de483c388f2eb31985d7ac317b4a6f51303b8b7d2f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/pickers.rs,aevora-source/apps/aevora/crates/desktop/src/kit/pickers.rs,4987,ef7e4dbaa4a07cef9184d983b9f2e77ea3ff9c44ebddbb98a66976eef1a5ef68
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/steps.rs,aevora-source/apps/aevora/crates/desktop/src/kit/steps.rs,4138,d8ce220e3328259dbf4ed8e03a06cbd6546ae9b3e32a457de5a3cdf6fc23d089
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/table.rs,aevora-source/apps/aevora/crates/desktop/src/kit/table.rs,7647,c7a4d9e0eda496ad42b9ce3b306d7df414ad93d870d9d30f6f442aa498560050
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/text.rs,aevora-source/apps/aevora/crates/desktop/src/kit/text.rs,11586,7463453e85ec10a3101b350e3b6575e1af6f6cca6640663b4418d5f60385ffef
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/kit/walk.rs,aevora-source/apps/aevora/crates/desktop/src/kit/walk.rs,2585,c4800cb50e4a84560bc2188340544e0dfd2c8b405052a21e404e75781f78ecc6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/lib.rs,aevora-source/apps/aevora/crates/desktop/src/lib.rs,2453,c4265f44e2ec113a52d9dd060f7b2a5ceaf3f40d96d137ce449327e94517b69e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/look.rs,aevora-source/apps/aevora/crates/desktop/src/look.rs,8238,c624aa5eafa07b94cc7341592e90eb17458bb615f22708b30e3c488a767bcfae
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/main.rs,aevora-source/apps/aevora/crates/desktop/src/main.rs,780,c0756ce6bae39107fe2db1aa8cf8a6523056b40b11c0223f08193ef636dbd33f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/measure.rs,aevora-source/apps/aevora/crates/desktop/src/measure.rs,653,8f1c7996063fb27cf437ff8e920df0ef12783bf2db65631061658d57986d0887
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/palette.rs,aevora-source/apps/aevora/crates/desktop/src/palette.rs,30065,913113402f965a96b1066c78ffabebed06de5c0917f0d7f4929760abcf29b227
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts.rs,aevora-source/apps/aevora/crates/desktop/src/parts.rs,10646,2a6bd69618b38add989cd97db1417f27fde246e46be464c3314d71d1ab9ebb85
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts/block.rs,aevora-source/apps/aevora/crates/desktop/src/parts/block.rs,10137,b27072755551aea16c1f3cf3905520996c316a1d85052ddea4ab09d254851cf2
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts/edit.rs,aevora-source/apps/aevora/crates/desktop/src/parts/edit.rs,10707,73bd8217ac819d8640c03d964f5917f709ecb15ab25e95d2e0d66ff128e6e865
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts/look.rs,aevora-source/apps/aevora/crates/desktop/src/parts/look.rs,16533,8ce5fbbade258c629ebcb173cf493dd95845d4d1b562aca76f9ceccad1bf5b43
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts/pick.rs,aevora-source/apps/aevora/crates/desktop/src/parts/pick.rs,10067,c7176d7cb89924e36d851281d3449328fada623ac16945bb69809fbf90edcb6e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts/quick.rs,aevora-source/apps/aevora/crates/desktop/src/parts/quick.rs,4907,811a74ae955642d680b6c50032903b41d874f34665cda4ab863ae825fd7a22bc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/parts/row.rs,aevora-source/apps/aevora/crates/desktop/src/parts/row.rs,25016,b166d39a7b73b32652d820b8b60bc28379a5ad5ed980f4c357e55cd4cba19c81
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/rail.rs,aevora-source/apps/aevora/crates/desktop/src/rail.rs,6014,57b6d6215fa824020da5f8cb990d1c3a6c3eac55bb7f562cb8a80295d0640fa1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/reach.rs,aevora-source/apps/aevora/crates/desktop/src/reach.rs,28853,906db1cc026c1e4c5642c51164bfa64ad18d92694aab5fad9ef55d6ab3766a4e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/remind.rs,aevora-source/apps/aevora/crates/desktop/src/remind.rs,12859,ba97f83ffff153410caf812b30b74f5ff4cf6787ec6356f4787534db959d9696
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/route.rs,aevora-source/apps/aevora/crates/desktop/src/route.rs,14007,233c93eba10c1256c84772fae35d1a0f9c3201e70bec84281c583c2144d27836
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/samples.rs,aevora-source/apps/aevora/crates/desktop/src/samples.rs,16208,92ae9123fc47cfc743e911eb8f2339caa91d25c38538af852bcc2457b36c9110
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/sheets.rs,aevora-source/apps/aevora/crates/desktop/src/sheets.rs,7047,aad73f2dde6b26d890f22a368e6413a09aebd21073e54609145e7e6addee6f42
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/shell.rs,aevora-source/apps/aevora/crates/desktop/src/shell.rs,12938,dd6cc5ead27800903c0372a407ee899db9b8e64a283a2c72aa2edf49bf964656
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/sidebar.rs,aevora-source/apps/aevora/crates/desktop/src/sidebar.rs,36859,1577f0592be7cf1a400930302a7a59f5ecdbece48bfbdac725fb7b27b8d3404c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/start.rs,aevora-source/apps/aevora/crates/desktop/src/start.rs,6458,e94d6cc21d27774e0a7fee6e9eb553ed4a333b4be7ac96cdf4dc78373ae03c98
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/tabs.rs,aevora-source/apps/aevora/crates/desktop/src/tabs.rs,25431,0734c3aa8eb0e7f89bea11110e85d7041a7bcbc8e1831767bd3a1578d70e5e23
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/terminal.rs,aevora-source/apps/aevora/crates/desktop/src/terminal.rs,1572,2c2e5a9cff149ca9264f1f3ef3b151e856f24dc9cd7f85e6c86d4252ab614141
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/testing.rs,aevora-source/apps/aevora/crates/desktop/src/testing.rs,9129,05cde710882fc5ec502bc315b4a8e6388040892a6070131dedf2d750f1e69b96
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/tests.rs,aevora-source/apps/aevora/crates/desktop/src/tests.rs,29486,a88edc98cec0c834aa05079395699e66116338bdf6c4db28cae8331315f2b6cd
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/theme.rs,aevora-source/apps/aevora/crates/desktop/src/theme.rs,22829,7d3660e82a788068f3c4242569e1ba6a5581814190d638de5c77aa9a22f6c231
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/timer.rs,aevora-source/apps/aevora/crates/desktop/src/timer.rs,11973,5bf73829db7867af0b699aa6e510746e73ee03b0e05dad34de423d9a1ef61033
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/toast.rs,aevora-source/apps/aevora/crates/desktop/src/toast.rs,12844,c5ccae4f4ed4807703ce2743920a17a6dfb260091912ae073852895f9903d266
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/agents.rs,aevora-source/apps/aevora/crates/desktop/src/views/agents.rs,37439,f87a61552880c857bea24898f8fabc2e5af7017373eff4df69340bd51bd02e3e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/agents/runs.rs,aevora-source/apps/aevora/crates/desktop/src/views/agents/runs.rs,15130,96d9d9a3b0a0569cc3e33aa9bf6c7f00b5a34375f85db362a8b515504f3856fd
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/bar.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/bar.rs,11706,f19676d606cf29994f67ecbb29b2e9811febff98141975ad8b933801aa69fa2f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/cases.rs,1565,62e45a47943c1e698913dc6015bfd631c393327b520e73caa0852773902ce98c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/day_panel.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/day_panel.rs,27187,ef2c76a2cefcd6e84c1999b352beb2454dc6c90b02d87d1ec8288d9fb5fe9257
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/day_panel/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/day_panel/tests.rs,7475,951ed256503335d679b746914c458cc7a895298f8cc56c1dfd2acd2520558342
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/drag.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/drag.rs,29083,60d954785fcb7fcee9895eaa73e9f8908f13864102009bbfded8ab699dcade4f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/entry.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/entry.rs,33882,4fdc65a12e35549bb03a8d12df5376b04670b6a031e70762fe1d83564ebbb0ff
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/grid.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/grid.rs,33326,bb5fe4f512411adbd45a01ecbefab2ff12bfef6398b579fa129a10136c7c11ea
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/layout.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/layout.rs,17449,a11b6c76a52e1f3c9000880f865ea4f87a6a374a12175dec84dbda738bc0d96e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/list.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/list.rs,23828,91cec4cbccf37cf9de338bda5edba567ec7f33bdaeed95ee7b467591bfb44344
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/list/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/list/tests.rs,2871,4f3e2f08ffb08915d96142aa09edef731e274881de08653c180cefa312699216
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/mod.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/mod.rs,18130,33d7b0f10c163440c85c8e7c9cfccc65656b7b7694cd4cc4bfc784d90472e260
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/month.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/month.rs,28025,2026d40467154e74c8388996babbfa985f2c49eaeccb849041c5bd8da432d4b3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/month/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/month/tests.rs,2667,4dafad77844170dc4af944862662b7e7c2a96ec337967db86fdd60ca4483d947
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/period.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/period.rs,6489,e6e3c5ac6c9c860e3a4981c33995551fb4b7e109c05cd81e895c619e2da0b3a6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/quick.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/quick.rs,27785,cadea835dcd018895b3ae3e4ad3444e37607da6898c580017fea99707fd4f2ac
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/side.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/side.rs,39785,f66e9e024f654d9d947046d698d8f74a787e2d73daa1fee86eb4cb86cced01b3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/side/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/side/tests.rs,9104,827d820836e0e19513fcb1a6a3d7f4bfefa20f85fc7409143710ebcc0c3af14a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/stage.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/stage.rs,9731,4ba21366b8df7392f4d3d73484feeb3e334c6c2fcda41f4637f1e8b02575c885
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/calendar/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/calendar/tests.rs,35873,c6d6248a4faf440629eacf28e1359a95032208c052b2e33c0d5dbd8a581d817d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/actions.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/actions.rs,39790,2e1999a701e364ce893a32647d3ef7f1d340e7c357e8277c5460ea1dcde30078
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/agents.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/agents.rs,5773,8063b8ff4245c47aafd60909e691ea27cf5d187cab6ce88a2e0384c0c05ac793
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/bars.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/bars.rs,37877,b9efc56e5c30544c2c94a2bff45080ccb5d6cc3c874410a325954e19fb42c3cf
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/camera.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/camera.rs,7672,f48f34553c7c2e83034eb7ce2e7b5a5af52d4539ec1034101b09b22a4e3b612f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/cases.rs,1642,3d87ff4849808638d593c583b70d5573907f6fa8984d34152848e36ec51fe3ce
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/clip.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/clip.rs,12806,942302003c6f56c5875ee58e4a4663ba03c2d3c91d323ac08aa58a9cddb3b629
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/dialogs.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/dialogs.rs,12970,c9a9849d8ede40582fed40f78f674b5ebb8d5b0473ef37b46170d1cb3552fbae
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/drag.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/drag.rs,48675,50a5676e83b623390471ba38181845ea6ba1686defef8e26174141a0c41cb632
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/dragged.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/dragged.rs,12390,b762e4eec0e33326c185928490f1475ac9fd78f3adb9eeb69d09c3f28e357f6c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/gallery.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/gallery.rs,34735,eaf8996697f1d66baa980851578d444f3869a987031d4351528ba6d3b9d51269
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/hit.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/hit.rs,10648,51412f162f2b30d0a1f35538c3661721c20b4ef7fe72ffd37e2dcc2fb5fecd4d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/index.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/index.rs,8274,3f35bb31aabbd5c436c03e0d577c1ee4c863fb226e8a5960ec36f265507b817b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/inspector.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/inspector.rs,26621,9053521a5d2f3a8c41ebadabb7f170153c7eeee52f3b49b73815435046331f77
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/keys.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/keys.rs,15482,5a96713fff8faf869d67a975bc08e122dbca8bdc469ceadd4c0aaf587d26dd3e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/live.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/live.rs,6038,642d2893047b9f4adf3135f84f1517ae13d194c33291b35d06e9e8a1c0a6cbf8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/marks.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/marks.rs,19885,a7072f83fcc3aa5d4079930ccce6295d53427e4d00dbbae391687e49ff8edbfb
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/menu.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/menu.rs,17642,8b32ed38244c9789ea9c5cd85912126673cacf8a7fe4a9903ec783b1d81a504a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/minimap.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/minimap.rs,4902,443b5cef9ca909c36a7d2eddf6fa4734574a113ef6346a0d13a0c733af9f1ebe
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/mod.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/mod.rs,511,29642c653b106f84b6262f6e61dcbb9a151130052ea0d630a8a78da6ff8be9fb
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/names.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/names.rs,5498,80e7b76c9a0495495e35a222ad0841fc1425067e3559843e2a09dee4aa4abdb1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/paste.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/paste.rs,8487,a7cb4faa41ea1fd215aff9b6973fda2d319d5018dd947d509425e702ea52b09d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/pen.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/pen.rs,15676,cda89cd6341e9409911f5500d577632aa29675cf956c22d05b786b9e7a53844e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/pictures.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/pictures.rs,8516,e3ce49190f5441499f9687a36bd789fcaf86c5affd27b6e9f734f9caa4208d4f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/scene.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/scene.rs,38783,d6ad5883560be6e73cd9178e17ee5f3ff0ef831a8ddf17c5876cb7d9ac762978
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/search.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/search.rs,6228,57dac9d4327548f44f77d584ba105ed01662638484a3117df089e7da42db9103
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/tests.rs,41709,ad3ea69fcca0abe7c907e56e59523e4ef4e0e37a25775dc317ebe03d72e4bd04
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/tree.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/tree.rs,11307,83bbd1a5656ccbcd9bc03f9e0b51617849cac2c2801e41a1053b4306367ce07b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/typing.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/typing.rs,24599,0b40fc14519b552c8aa7466e55df5ae21cb43264c734d8bdd4f2128c62a50251
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/view.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/view.rs,33597,e93475c6cba6a035b1117fde509f5b6a5a6b3a9e65ce713de60a869c44b0f084
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/canvas/words.rs,aevora-source/apps/aevora/crates/desktop/src/views/canvas/words.rs,23148,535108db707e15c085d3ae3c35f50abc3987ede3654676d6693d3c720d80c270
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/cases.rs,2664,0d8215f3a8591e2ceb037469bc0402af0da45fb0f07d21e4833f47ec5377065b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details.rs,aevora-source/apps/aevora/crates/desktop/src/views/details.rs,12798,3754b29875e03e41564642c4c04de06b94582f29588e1407f86d55021558d944
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details/act.rs,aevora-source/apps/aevora/crates/desktop/src/views/details/act.rs,14209,fef57e9821c27750e2e099c946dbe71c68353d8714536040e57415264b175e4d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details/facts.rs,aevora-source/apps/aevora/crates/desktop/src/views/details/facts.rs,8855,77df7c426acd62848caf1ec274714a41669222004101c3589d0510c1bc3ba72c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details/links.rs,aevora-source/apps/aevora/crates/desktop/src/views/details/links.rs,7291,20478189547871bebcf1316dab8497ef480fb384f3724011a19f1730e91fe709
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details/subtasks.rs,aevora-source/apps/aevora/crates/desktop/src/views/details/subtasks.rs,9439,60f5268e625206c60fceb9a6699d11f1304bdfc271dbe46a40aeb992d94811eb
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/details/tests.rs,27312,7d16f30d209e79b364cc9028fcc090a6912ca4150fd93c6621bde229d5f5a050
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/details/timer.rs,aevora-source/apps/aevora/crates/desktop/src/views/details/timer.rs,3359,8c6472776226432c8a2ea14d23a38f84591c7b96b25f11fe6fd9c1703c5d6762
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/edit.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/edit.rs,8644,1e1115a7b4e0ad9145c0f379507a406c91cb02191a2483b4cb95794bef0b9a72
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/extras.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/extras.rs,11259,0cbdd02f1787d5102df4d148b37788e0bb0b403333b6bc5fec3c73590f3825de
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/mod.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/mod.rs,17688,dff0f45d3efec787342a7139d58f17039abbf5e32b2ca2ebbc7e8e64a189d7c0
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/repeat.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/repeat.rs,10855,1d25f2f34dbe004017c3730594ed00e712155930ce0bba387168e00400d2fcc4
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/rows.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/rows.rs,9787,c7ad87aa3d68ab8515d0d4df0bc6b1ab24a71921c2babb0c0f145a342e61ae96
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/scope.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/scope.rs,8277,e7fd9501ae124d2962b824b6a81e34bd566fc60f0172d3a23ab47d3a63e68831
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/tests.rs,21044,8b6b25edb3d3a95be2b85f0385f1724e8e2395fb0a17e6a30fd1a8de45606449
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/event_details/zone.rs,aevora-source/apps/aevora/crates/desktop/src/views/event_details/zone.rs,9016,5d95f581dcedf3b4aed6ee636e98c3867748001b94dd13a1bc51f993ae07b026
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home.rs,aevora-source/apps/aevora/crates/desktop/src/views/home.rs,15783,e245571abb001d19f4384d42c401e708ea77b0d9209c99498f6ef45487cf56ed
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home/add.rs,aevora-source/apps/aevora/crates/desktop/src/views/home/add.rs,9092,34c9060a6585188fd59bde1f736b1b7e324e607dfdb9b8297cb2f30dcb7c4abd
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/home/cases.rs,5997,fe1caf126100ea5ebc63b340dba679ab17098dc558eebc56c7be837cc2ecf2ca
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home/events.rs,aevora-source/apps/aevora/crates/desktop/src/views/home/events.rs,8669,5267f27f0ea827a29b372c4f0b2e0fc35b35d6c459cdbca4aa67220234a3a1f9
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home/groups.rs,aevora-source/apps/aevora/crates/desktop/src/views/home/groups.rs,8445,6ae7836de784c0aa9da508b0ed067bc0df43ee61491255dd9bb584f29ceb6c15
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home/list.rs,aevora-source/apps/aevora/crates/desktop/src/views/home/list.rs,21687,0ef08cb618915dd37c2faaf0958e54addd51609ef8be206b88f2eebe0e8d732e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/home/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/home/tests.rs,25819,1a7d7742ed905abc3079b799534de033986bfcf197f7ea43f9aaceb875f93a28
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/mod.rs,aevora-source/apps/aevora/crates/desktop/src/views/mod.rs,6109,122964af43c8fcca5cf0272daf3eae4633007502da450ee7d71fb2367070be1c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/actions.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/actions.rs,51540,1dcabc2620690c780833c2e0b9e173b5c524c8ae35c624b0bbac60ede75dca99
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/buffer.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/buffer.rs,22097,a67380dc488c112eb3310931cb21e032cc860d3dc4485736d0b77355af60e9d3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/cases.rs,1834,14a9b3df544fa3cfd1a1f69c09d86766f9647cb5ce7f42290be32b04ac2ae1d8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/columns.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/columns.rs,8769,13e6bcb9e975792dcedd18aaaab470116e992f1768e3961c8aaa825d4eabe153
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/common.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/common.rs,18727,786430cedece78ac68038654fc8e7ca9d6c0da653dcba574f71e9ff84349f605
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/doc.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/doc.rs,11075,7dc8bc5c1657e040601bff329e68809c433a8f596826f2ca25822f1c610595d9
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/editor.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/editor.rs,46991,20010062e9211e9f4d46c8f46ee6231dbc363e7666acc1378550cfb36c7fd801
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/find.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/find.rs,6804,8482be4328723f190a7fc81d94ed2a0f628c8ad8cf3ca8f4d90115775d6919a8
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/folders.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/folders.rs,7391,40af66f6ed53b5147ec28aa65e7f0a0cdbfebe9c8c0228c0459143719e020f51
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/gallery.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/gallery.rs,14403,5d83f0cb48ba7ae37aac7d2126e3de0d8b56fab7961970290e437d1937e47493
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/handles.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/handles.rs,15308,e9ab778832b59a753e24b9105f1bdf0cbb0363d3a2563e8bc29766c7d4496d19
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/highlight.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/highlight.rs,29195,2c733dfd002c7d3695349836e0906a130c10e8d6873dc21707e8f3af6f429bf5
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/history.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/history.rs,9079,6e6ab832d7f6206356b97fba2b5d31a15bc3a8bf4ad66309f785a1db04067a60
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/images.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/images.rs,12767,38ce0406ab8db331ba968a96d5d7450287c5501b0c1dae891b4318867f12bfb6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/inspector.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/inspector.rs,21569,fd8eabc8261a72728785d28584c8ece58606a851b227453a9582f78d5f7bb845
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/journal.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/journal.rs,21902,0ef80b3913eb6e507b0b95c88e478e8a593f26682f6c3fdd704ac09c240c267b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/layout.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/layout.rs,34920,740ca0c24eb3f3a8acd57cffd1df74038737bdaa2ec6b1c04eee149b61473c0d
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/menus.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/menus.rs,24075,990d7db2ac67bb0a4ce631fd2e2eb42c43a54505388c7742dbad77c04c7e07a6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/mod.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/mod.rs,567,cc671ee22cc5cd2e6afcdca4a0dbfa68c8a96d6b5b8bbdb502275f66effff87e
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/page.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/page.rs,129428,26e401d597113c70b219bf9c3137d79330ced90715dea4ec2d730480112e66ac
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/paint.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/paint.rs,15367,869b29f367bb9df90fc2c6b885e720d281de64699316bd2152506efd27e20ad7
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/plain.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/plain.rs,2712,026da4c860d829b2bb03b38bc13404363b55c7abe69c464430778ca20d35a571
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/plan.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/plan.rs,6702,e19210edb1cf19b8561f1bb7655b7949a888846e2f3e9ff237a6b64e7a4f1fdc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/shelf.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/shelf.rs,41099,dd3ef5fc0685bce2c85fdb6287bbfbe8145e85f85898b6c0683dae69707e5321
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/pages/table.rs,aevora-source/apps/aevora/crates/desktop/src/views/pages/table.rs,68921,1abb8b20ee960cb8a1f882f4170275f6b525c5fe6825df099ba549b234c1bf3c
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/projects.rs,aevora-source/apps/aevora/crates/desktop/src/views/projects.rs,17115,94573478f3777e205cc22103f0390962d33a0fbd3890baf3ca7aa028cc24cbfc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/projects/activity.rs,aevora-source/apps/aevora/crates/desktop/src/views/projects/activity.rs,9373,abbee7d6208c2ad6e90c0b9ed36c03568ba0b9f18c3b0d6ff56b0795aaa64aaa
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/projects/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/projects/cases.rs,2212,1bc80eba9734a3bd7c0bd386940a48dee88adf7f70770dcd46455a7f8344371f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/projects/page.rs,aevora-source/apps/aevora/crates/desktop/src/views/projects/page.rs,44040,7a05609ed19abe1b704b67efca77fe93bf37c368c3467b1f99bdbdec812da1fc
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/projects/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/projects/tests.rs,18681,6cbf64f585910a8ae392848b1a1ccbcad8f446273e0d1bb94bad6b4f96fd582f
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/search.rs,aevora-source/apps/aevora/crates/desktop/src/views/search.rs,44878,5989d151bcb70fb380cf9f386f65959979a7525e9e382ed90abb8e9f2200f2e6
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/settings.rs,aevora-source/apps/aevora/crates/desktop/src/views/settings.rs,12337,c2c853a7cbbafea8f88740fcde88ec9eb067cb225afe69b7fa0d897257901e53
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/settings/about.rs,aevora-source/apps/aevora/crates/desktop/src/views/settings/about.rs,2609,cd95b0f12a43deaabdb761d03adce6d505f6f222ddb9beecb0628d2ba22c54a3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/settings/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/settings/cases.rs,1108,926079e01a858828d66cd0c4a52dbd0d0dac98f2f4ee239c9ae6a7a57a8f4bce
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/settings/data.rs,aevora-source/apps/aevora/crates/desktop/src/views/settings/data.rs,24662,e5fbaa0b8eefaf04066eb5fe74a3557618a90452e8b8ec051cc5085400e114fa
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/settings/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/settings/tests.rs,28279,3b97af783c5fd145b6301660d711bc4d86893952bad0847abcb76de0a8c90b07
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/settings/themes.rs,aevora-source/apps/aevora/crates/desktop/src/views/settings/themes.rs,4671,c87e9d36c4e17f9840785b8fabda7b651c61640d7c4165b2521703b0c0954dc3
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks.rs,19593,e5bf9c38a9dab318ce9109d87a97c37c3b750795a1bd8197414285243ba1d829
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/act.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/act.rs,8792,1f13efde01a8a43b3d2c8b4a7ebcd8eb07bbe2dc35873d0af91d5e6089e4b233
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/add.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/add.rs,7942,7b4ec708e5ee3bb4231cbc6df66f83fd9c74335644646ffa96ffa37c61241a12
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/board.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/board.rs,9892,d10f52c53fcd9f45f3ceeefb0557c972f134324ba5ae5d1026a953ab0773ec6a
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/cases.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/cases.rs,1544,a2208ac5f18239d388de0be03688081364eb9f32ba5c04fdf381c5d59be9cbe1
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/group.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/group.rs,29663,a88d8b23a42ce5753fee5431689c3daaec929ceb67eeefa3949e569637ab3fda
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/list.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/list.rs,18390,8cd1ef7b3948646fe160a4512e7aaedf0710b64baf1e0b48928e937e2a096e86
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/matrix.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/matrix.rs,11019,18106340f635f2773225a39a749c98f6aea641834272a7b3b55c811aa6bf9f07
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/picks.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/picks.rs,27719,a014ebd5371f1737ff5265394b6efc7d7a7f9f866ad1dfd7177f66465aed0035
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/setup.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/setup.rs,13696,2481a38822c7608a8e52b6ef880649074a93ed4e2a4b619d97e5f33432a4ae9b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/tests.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/tests.rs,41207,3e5d38cc23e80dd52b8df340c2e8bab4b347ddaf61806c0a3efbf2af15c53867
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/tasks/week.rs,aevora-source/apps/aevora/crates/desktop/src/views/tasks/week.rs,28340,6904e37d5e26114b6205ffa9904c8e96cf7ab969562bdb1fa4ae65727b8c5828
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/views/trash.rs,aevora-source/apps/aevora/crates/desktop/src/views/trash.rs,28328,17f882c59b16a8c9ddbbdecf5933546b613bc05290664f6bc7ca522d2e7e442b
aevora-source.zip,aevora-source/apps/aevora/crates/desktop/src/welcome.rs,aevora-source/apps/aevora/crates/desktop/src/welcome.rs,21656,e315431df1a809caf474ecae1f3597261d80fd33893b85109be086ce8c249d74
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/Cargo.toml,aevora-source/apps/aevora/crates/geometry/Cargo.toml,159,84269f1d80cf59608c0e40750ad9387ea8aca343b64e853e9cea64fc3b5b9fb1
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/build.rs,aevora-source/apps/aevora/crates/geometry/build.rs,3487,5864f97cb191b9e5cdd236ba1bb38eba6694c50a983f64bf8ed723ca36d2bc05
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/examples/bench.rs,aevora-source/apps/aevora/crates/geometry/examples/bench.rs,4993,c76148a4ea9adebceace03425db58f12cbd51a9b22ecb6aa526ff60e7312ddeb
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/reference.rs,aevora-source/apps/aevora/crates/geometry/reference.rs,2578,8290029d2440c4911f189862e80528061268fe051557dcd94bc2365abb05e2aa
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/ffi.rs,aevora-source/apps/aevora/crates/geometry/src/ffi.rs,6096,924d6ecc496835601976421bab0a5cba05f3a323693c492493b992ad4ab1671a
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/lib.rs,aevora-source/apps/aevora/crates/geometry/src/lib.rs,338,6a049b0255e2feda36ba69b86bb34b3cc8d81524a5ea298812ac775441252f92
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/organic/apart.rs,aevora-source/apps/aevora/crates/geometry/src/organic/apart.rs,7579,2df814e1787ba3f9748be5997b83519bb7793570e2d3b825d7ce356292072fff
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/organic/forces.rs,aevora-source/apps/aevora/crates/geometry/src/organic/forces.rs,11663,3b174040253b83fc779825654add27856f0be746c933a3f93d08dd7341344797
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/organic/mod.rs,aevora-source/apps/aevora/crates/geometry/src/organic/mod.rs,14534,c6483f0c9e6850e501899bcd8346ad9cd67c3f059e63c54d1f015c47c81b974c
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/organic/unfold.rs,aevora-source/apps/aevora/crates/geometry/src/organic/unfold.rs,3856,ed8f8010a55654af2213c33501bc558d6047296832184232e934e93ca7ca29ef
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/rect.rs,aevora-source/apps/aevora/crates/geometry/src/rect.rs,1776,56a657780b73b7b7b9363e6cd0dcb48e50b911487abd540099e6a0e24ebc0ff3
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/src/rects.rs,aevora-source/apps/aevora/crates/geometry/src/rects.rs,10225,6c6df0795b9de3cbce3a37edb638981e1c0da9f3d7840322e8218a05c66cd7df
aevora-source.zip,aevora-source/apps/aevora/crates/geometry/zig/geometry.zig,aevora-source/apps/aevora/crates/geometry/zig/geometry.zig,11225,c6ecce36e562bc4f2de8e6619e8b11ea453d75dee95651ac960804305aead744
aevora-source.zip,aevora-source/apps/aevora/docs/architecture.md,aevora-source/apps/aevora/docs/architecture.md,3815,873878e218cef70c003d94eb81296f7640d1eda6c95ebcc48176be2d9c17d2fe
aevora-source.zip,aevora-source/apps/aevora/docs/audit.md,aevora-source/apps/aevora/docs/audit.md,3771,f41ee7fc54c42d04ee0ff3f23bfb2ca9acc864c9c52bc19f7770565b3ef4c482
aevora-source.zip,aevora-source/apps/aevora/docs/building.md,aevora-source/apps/aevora/docs/building.md,2596,b971438f2e7d51a4fc84ad5452e31d88136456845cf4912766d0bf529a8b95f2
aevora-source.zip,aevora-source/apps/aevora/docs/canvas.md,aevora-source/apps/aevora/docs/canvas.md,4557,00536b6409b31f84475f0f76750890fc644b81ed6b946b02790c3eced95d2ab9
aevora-source.zip,aevora-source/apps/aevora/docs/decisions.md,aevora-source/apps/aevora/docs/decisions.md,2698,9c3fc0235a177ad56b47271f7b8fb5ebb310433b6d4ff5d84d358abb19b63371
aevora-source.zip,aevora-source/apps/aevora/docs/design-system.md,aevora-source/apps/aevora/docs/design-system.md,7458,7ae87dc11c42ccafaafe3ba555112e99160d4293ec952dedc5dde14f216fb69d
aevora-source.zip,aevora-source/apps/aevora/docs/features.md,aevora-source/apps/aevora/docs/features.md,14673,f9df1b501aee62a3f52ee966c33545c004724abe789827bbc6d4f4827ffe726d
aevora-source.zip,aevora-source/apps/aevora/docs/integration.md,aevora-source/apps/aevora/docs/integration.md,11820,35ccc1cf929e05aa01bf9e4547bc2285e3f5d2d02823b4863c04acc1bf99427c
aevora-source.zip,aevora-source/apps/aevora/docs/limitations.md,aevora-source/apps/aevora/docs/limitations.md,7008,a0d993462b7d50637921a0b7cd9a72c781e1947a5aca5f0d40b1cc0fdbb3a55b
aevora-source.zip,aevora-source/apps/aevora/docs/packaging.md,aevora-source/apps/aevora/docs/packaging.md,3642,0d237f42ffe9b006dacd77da181131559c8392bf2a089c0bb84e8eb231f1af6c
aevora-source.zip,aevora-source/apps/aevora/docs/performance.md,aevora-source/apps/aevora/docs/performance.md,4068,c21117799f8438a2d15e5e9d5b80228effa03e79a355897eaaaa10315b136dc7
aevora-source.zip,aevora-source/apps/aevora/docs/plan.md,aevora-source/apps/aevora/docs/plan.md,1767,59b9912b01b94a8bd0d38eff876ba5449cc55e2840df12f5f88817c223f4062d
aevora-source.zip,aevora-source/apps/aevora/docs/roadmap.md,aevora-source/apps/aevora/docs/roadmap.md,1055,9a823fd92cfdc30f94f53a69388841bce749e736517e480b22baf425f409e42c
aevora-source.zip,aevora-source/apps/aevora/docs/storage-and-privacy.md,aevora-source/apps/aevora/docs/storage-and-privacy.md,6647,306de3e91be40bc38db40a835ef5c309aca9ac0280f1c6ad331552b7ca165f6d
aevora-source.zip,aevora-source/apps/aevora/docs/testing.md,aevora-source/apps/aevora/docs/testing.md,2851,205ae4a9976319dd60b4f61f8fc2c46fa2e6b6c188993a37cefe169d426aca0c
aevora-source.zip,aevora-source/apps/aevora/docs/zig.md,aevora-source/apps/aevora/docs/zig.md,6328,267dff424f28ff8a681453edb6dcbe82ad4406f997f6833d555697bef524bcaf
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-128.png,aevora-source/apps/aevora/packaging/icons/icon-128.png,4915,1718d6f55be5770a3825a440c63e7fa1975561442cec90fce85663e6cc8a0d85
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-16.png,aevora-source/apps/aevora/packaging/icons/icon-16.png,744,d6deeb09d3311453e5b48e185336541e5077cde1b04f506003a2469003019a8b
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-24.png,aevora-source/apps/aevora/packaging/icons/icon-24.png,1192,8b7fb10473dc5fa4530609b1ca264ec4795273b0360bf28ffd1db46a14d20977
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-256.png,aevora-source/apps/aevora/packaging/icons/icon-256.png,11298,eab91f58e5368df9023737164a30b5862c362685d286bcb46d64a8c148141373
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-32.png,aevora-source/apps/aevora/packaging/icons/icon-32.png,1242,3d8ca144dc3a827456c7c8b8b089b7532c84f55d33a869003f72b0e1701ff367
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-48.png,aevora-source/apps/aevora/packaging/icons/icon-48.png,3031,e3bfa2c194996911773cf0b8f310ca8f722a7c841ecfa18aa84a0fccc0e5f914
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-512.png,aevora-source/apps/aevora/packaging/icons/icon-512.png,28171,3f3b60131475a9375d1d1dfd1b1fa9d3e88c88e3cf6360524f2b9730a8a23600
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon-64.png,aevora-source/apps/aevora/packaging/icons/icon-64.png,2410,b73bf88224c2141bb2e97e78632b552ca0fd543b2ba1278c2f07c384c8afdd6e
aevora-source.zip,aevora-source/apps/aevora/packaging/icons/icon.svg,aevora-source/apps/aevora/packaging/icons/icon.svg,475,24650e42b2447adbce5a9a40effd67cbcc8a62c55e06c94c9d8f29226f88b057
aevora-source.zip,aevora-source/apps/aevora/packaging/linux/package.sh,aevora-source/apps/aevora/packaging/linux/package.sh,2376,76ffb2a3dd087793504f286ca915b4f901957a3863ee806d0660d1d083b23be1
aevora-source.zip,aevora-source/apps/aevora/packaging/linux/uy.vo.aevora.desktop,aevora-source/apps/aevora/packaging/linux/uy.vo.aevora.desktop,359,0fb36dca77565c28d4e6e3e687a8691e047e21c4f30d5b83cafa06912f271ea4
aevora-source.zip,aevora-source/apps/aevora/packaging/macos/Info.plist,aevora-source/apps/aevora/packaging/macos/Info.plist,1237,b5e741b4f28784753edf2255d4c1db74082ba3def0b2edc38c6c1f5386b76573
aevora-source.zip,aevora-source/apps/aevora/packaging/macos/package.sh,aevora-source/apps/aevora/packaging/macos/package.sh,2599,acd709953151d8f140768d73f8b83b42b81b8658fa97e807e3d9bd17f907d555
aevora-source.zip,aevora-source/apps/aevora/packaging/macos/read-me.txt,aevora-source/apps/aevora/packaging/macos/read-me.txt,882,11315a81880069f2be01f4f9e9546dff1cbcd1185085bb4fdbeec9800023b927
aevora-source.zip,aevora-source/apps/aevora/packaging/windows/package.sh,aevora-source/apps/aevora/packaging/windows/package.sh,1849,5dc0ca398daaae96d1ecfce58e29a54ccc38c4831f17ec97d3b90c48ed53f3a8
aevora-source.zip,aevora-source/apps/aevora/packaging/windows/read-me.txt,aevora-source/apps/aevora/packaging/windows/read-me.txt,1166,a1285aa13324f93fd31226e8d32cd974ab31cdb917bbedf58a3ce5c421bddb62
aevora-source.zip,aevora-source/apps/aevora/rustfmt.toml,aevora-source/apps/aevora/rustfmt.toml,45,93ed1668bb2ca659e88711456b72320bf2f53369ecf278c4a61af0cb63cc3a1e
aevora-source.zip,aevora-source/apps/aevora/scripts/crash.sh,aevora-source/apps/aevora/scripts/crash.sh,1037,2f0518811af331f09107aa252a74a5bc8de2fa5e57c674516d28fc37a93c63b7
aevora-source.zip,aevora-source/apps/aevora/scripts/e2e-vouy.sh,aevora-source/apps/aevora/scripts/e2e-vouy.sh,6375,4d2c09715d71734d9f1cf8451bf23128a0dd26988d9efc8c384276235aba3a1f
aevora-source.zip,aevora-source/apps/aevora/scripts/e2e/change.json,aevora-source/apps/aevora/scripts/e2e/change.json,950,2afd1cc54a8f9b7e33d34b74c8d65a77c58c1a139c702164a83af2c3514a692c
aevora-source.zip,aevora-source/apps/aevora/scripts/e2e/make.json,aevora-source/apps/aevora/scripts/e2e/make.json,585,447c5cf8c5c4e58d714a39b214af06a550fb7ddcd4ca2522c07a4f895651a0bb
aevora-source.zip,aevora-source/apps/aevora/scripts/e2e/model.py,aevora-source/apps/aevora/scripts/e2e/model.py,4321,db309d98b11c5dd0f63c5f86bf67ca4f3f41e8607e1a77fc1189a08f1d5c5cec
aevora-source.zip,aevora-source/apps/aevora/scripts/icons.json,aevora-source/apps/aevora/scripts/icons.json,3712,69de4767519e00db5b175c26d97e0d87ce10dd897ba9cbc9b154395c1b2f986d
aevora-source.zip,aevora-source/apps/aevora/scripts/icons.mjs,aevora-source/apps/aevora/scripts/icons.mjs,2313,fad75e3a31594bb531ba341b2972ecaf023883918077e5ca951e0f8256cb82f8
aevora-source.zip,aevora-source/apps/aevora/scripts/licenses.mjs,aevora-source/apps/aevora/scripts/licenses.mjs,2432,e7e19f6d54307b6e1f73efc8968585aafcd9ceb0675f99fbf55b141cc3014845
aevora-source.zip,aevora-source/apps/aevora/scripts/measure.sh,aevora-source/apps/aevora/scripts/measure.sh,4818,82c4a2c8a20090a7e2fc5603c9bb152b1ad3dfbde62e94fcac0a773d0d4842be
aevora-source.zip,handoff/design/decisions.md,aevora-source/handoff/design/decisions.md,4286,e9e804ad731080f6c49317b6dbc8c47842bc7086d59555e6533d1090ad901d32
aevora-source.zip,handoff/design/calendar-direction.md,aevora-source/handoff/design/calendar-direction.md,5103,4e672772ec2709c6e97bbfec5e5b54a8b0240b9e3684cf06151279124e5c2688
aevora-source.zip,handoff/design/spec.md,aevora-source/handoff/design/spec.md,75078,8b335e9a066193fce5d0abb81db19d2c84bef478def32b117f7b8974bd3306c8
aevora-source.zip,handoff/design/findings.md,aevora-source/handoff/design/findings.md,21222,ab0fb9a7e38e0751b20ccf7550e4c9c5769472d53f24684a39156365bd9b018e
aevora-source.zip,handoff/ci/aevora-build.yml,aevora-source/handoff/ci/aevora-build.yml,3095,b662f9e1487f0b57d5d20b217081714616fc3bb12322af4586d573cb07c2dd2b
aevora-source.zip,handoff/HANDOFF.md,aevora-source/handoff/HANDOFF.md,4420,c8865841d7792f3e4709df96ea8b12c5f34ea6f894ff6219cedf16ad653319fd
aevora-source.zip,handoff/TEST-RESULTS.txt,aevora-source/handoff/TEST-RESULTS.txt,1280,0d06e28368d02e19635977d14045eecef090d177bc867f4a6ac03db6fb8d5b19
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/json/wire.dream,vouy-dream-work/dream-trial/src/json/wire.dream,1131,f2a2652665ac06e233ba5d6b9073e4ee0e458b0c0cd03b460c12ceacfdee3c01
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/json/tree.dream,vouy-dream-work/dream-trial/src/json/tree.dream,9617,72dac38fc02ac3c17a6ed3813d54a836bbf38cf408f9ff7b17cbeeb2c19eb042
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/lexer.dream,vouy-dream-work/dream-trial/src/permissions/lexer.dream,11588,33ce7131af7984b893476ce24a4897896a6ae0750477e0d00d62553dea4b3b8d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/strict.dream,vouy-dream-work/dream-trial/src/permissions/strict.dream,874,5e5579961e6b3237ecdf58bc713eb647ffb9d3db8077888173818588958f486c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/planner.dream,vouy-dream-work/dream-trial/src/permissions/planner.dream,17027,352e613379f154f906ca3b2736cbe63ede26b26020f56b52346e4896e72694d5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/risk.dream,vouy-dream-work/dream-trial/src/permissions/risk.dream,7853,1b568a2b5749a3a42ab6dfb71b93982a28521b0cc8454a0ced823b2703e1a3c1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/rules.dream,vouy-dream-work/dream-trial/src/permissions/rules.dream,25920,7647733fbb819a22876bcf1fe8928942fca4b410a1128d67b124ed91001f7a94
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/reversible.dream,vouy-dream-work/dream-trial/src/permissions/reversible.dream,10868,7fc689ed1485c098cdff5d2ab941093f68809b32f8cf68d27d31cebcfd50dd09
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/review_policy.dream,vouy-dream-work/dream-trial/src/permissions/review_policy.dream,6355,d714511ea621c22843b533be1059d99b36b6b099de631fcad651b3b6960d29c3
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/safe.dream,vouy-dream-work/dream-trial/src/permissions/safe.dream,1861,277373635cfaaa662172fca36083ba6c74a1260565a763e8c639ea6a3fc6e938
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/paths.dream,vouy-dream-work/dream-trial/src/permissions/paths.dream,5588,4598a4d845a12796142d0d0f8091f47db1cbe6a7285ce867d67aa8741b36ae98
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/decide.dream,vouy-dream-work/dream-trial/src/permissions/decide.dream,36995,9622de984c9cc3cdb419a363279deef7d9fd417a43e72477be5c86642e1d1471
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/evidence.dream,vouy-dream-work/dream-trial/src/permissions/evidence.dream,17433,f00937e23cae41c948a20c4db29fd4650192ae3c5fa82ad9f0205bc31c932456
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/branch.dream,vouy-dream-work/dream-trial/src/permissions/branch.dream,2096,681e0b8c9c5cc0c2e6055773a87d8428f4c018809556c619315181fd6c7dfe23
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/reviewer.dream,vouy-dream-work/dream-trial/src/permissions/reviewer.dream,20635,d068ac8304d702677fa4209789678b08c891cd46bd55e9b2c68c97e176eb294c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/gitsafe.dream,vouy-dream-work/dream-trial/src/permissions/gitsafe.dream,26777,48795dbb6e111802a9463605b541bc908aaca335bc88e31d3c86834998a59354
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/ask.dream,vouy-dream-work/dream-trial/src/permissions/ask.dream,12355,bd93becc402b8a76e9a50457a93852fb6ad66192a73639723273e0fb55b1b77d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/saved.dream,vouy-dream-work/dream-trial/src/permissions/saved.dream,10869,6572b6e48d102bc31b2a6017b84dc93b7058faf8f30d19f9b635834c412dee34
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/permissions/levels.dream,vouy-dream-work/dream-trial/src/permissions/levels.dream,4946,024ec94fcc53946f9d141e000d8e4dabdab6e3ad09d187a7f5ea4b6f0dd3a427
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/rules.dream,vouy-dream-work/dream-trial/src/skills/rules.dream,1291,682665256f96f4af57e6a36549cd5e0ec9f2ad747fafa5a92e7648cc85a31045
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/menu.dream,vouy-dream-work/dream-trial/src/skills/menu.dream,16093,a17fdd50a8c774bc23623e6df650830924d30c3aaeeb66bba0ba1458b5cfad63
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/frontmatter.dream,vouy-dream-work/dream-trial/src/skills/frontmatter.dream,15827,1ee5dc7349583ec763cd54c5c917e675a50a3668cdc339a92a8456dde389ac12
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/escape.dream,vouy-dream-work/dream-trial/src/skills/escape.dream,2518,ff8be0e67e83968d369ba49f3862f10c36585169fc0d365a45dec291d09c030f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/loading.dream,vouy-dream-work/dream-trial/src/skills/loading.dream,21165,711fce6597ac5e6d4c0d15ac6372d3646ec3e316d645b70ab77d241f0470e310
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/commands.dream,vouy-dream-work/dream-trial/src/skills/commands.dream,16927,5fbe12b7ea5dcee86b28d0f2d2750cdf5ca421c57e2772c3526c7a919f5be3c1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/catalog.dream,vouy-dream-work/dream-trial/src/skills/catalog.dream,25399,4457642dad752b315bedfb0f2a537402261fd948c813fcc8a4a7c0f718848bc7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/retrieval.dream,vouy-dream-work/dream-trial/src/skills/retrieval.dream,13795,4db9d8be5b16494c0b84e972cbdfd3ff9d87a6fa8ec04aab0a41a1ceb304fb68
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/install.dream,vouy-dream-work/dream-trial/src/skills/install.dream,19955,246bfd67094b751e9b4046cce8674f6cc39dc80523bc8b83d79e8427638c8983
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/skills/mentions.dream,vouy-dream-work/dream-trial/src/skills/mentions.dream,15366,fac60c4acb716fd7613e30deab8ff1beea2eb3ceda2437f83761919af087f0e2
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/codec_parts.dream,vouy-dream-work/dream-trial/src/provider/codec_parts.dream,36911,25414429e56726697f853c30f1daafc9afc301a6779a6eb88bf50f20e7560024
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/chat.dream,vouy-dream-work/dream-trial/src/provider/chat.dream,48051,d09d98a3f44fbf6872f699d1c27c3dc9b3d0d0764f04162ae8376bfa619451b4
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/http.dream,vouy-dream-work/dream-trial/src/provider/http.dream,28692,879879c288c18ea506d2fff73c47894079a721097c71bdd061a35487cc61d342
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/gemini_errors.dream,vouy-dream-work/dream-trial/src/provider/gemini_errors.dream,15619,98ddb3839900e2220d2fc24cf952b867d6c07aa90be517cceda45d6cbf4d4889
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/retry.dream,vouy-dream-work/dream-trial/src/provider/retry.dream,10519,045b0c8abeada0ff0e094648a2039db2c132f6d68f637828e3a4113c04fe38b1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/presets.dream,vouy-dream-work/dream-trial/src/provider/presets.dream,3170,7a1033da554c2d743bc3920521f8b0a2ae920cff535b0141fe6345341749a370
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/responses.dream,vouy-dream-work/dream-trial/src/provider/responses.dream,73402,8ceb5f9e1ef1620f4f9adfd8d7c887c641276ccba0a6922443ccc00aa24628aa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/plan_catalog.dream,vouy-dream-work/dream-trial/src/provider/plan_catalog.dream,11241,7be00d0729c8c84abe38adedbb0c878bc21769af7bfc601759c6f7d86b532176
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/sse.dream,vouy-dream-work/dream-trial/src/provider/sse.dream,4692,e777dbc4db403b31208a54f4d0662531cb4580768f3bad4400afa49492fdc59c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/wire.dream,vouy-dream-work/dream-trial/src/provider/wire.dream,7980,6587c958a8918d777487549145b3274637f5e9a5f8a5d41aecd5194357064fcc
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/copilot_calls.dream,vouy-dream-work/dream-trial/src/provider/copilot_calls.dream,10491,507b489ef69cf98849a82295b9b554cf047a39631f86e4a982873ddaf759f45d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/codec_probe.dream,vouy-dream-work/dream-trial/src/provider/codec_probe.dream,4039,1d7f86077aed295a43f698f1908421bf937a97c17b5e8ad27a5e8c8245057f8c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/gemini.dream,vouy-dream-work/dream-trial/src/provider/gemini.dream,42597,548d3f9a9c4d04935b8803d4c89e8b4e47c99fb6c2b88ef6a50de9e5acb7cfa1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/failure.dream,vouy-dream-work/dream-trial/src/provider/failure.dream,16538,543334ae85619672f88b061cd7f1f21e3e1cfc01a75d6dfa53026b777f15a08a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/copilot.dream,vouy-dream-work/dream-trial/src/provider/copilot.dream,13556,b003eaf1a3f24628869018ec2a25ae22b170a01c653c9c5531511398adf02e29
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/catalog.dream,vouy-dream-work/dream-trial/src/provider/catalog.dream,10990,43506f9b1e77b025af7e6c3faf5013079ad5a1ccfc49648050fb89f890940c8c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/anthropic.dream,vouy-dream-work/dream-trial/src/provider/anthropic.dream,45351,41a107b6da2190ec22f78545325790cffcabc69af33a33f66eeb3c72ee9cf686
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/gateway.dream,vouy-dream-work/dream-trial/src/provider/gateway.dream,52535,521324c02d2602e4785432329b1d8df74fc0ee9ca45b9a65d7bcab68ec637cae
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/built_in.dream,vouy-dream-work/dream-trial/src/provider/built_in.dream,19632,860a349143dc30208acc6519c6bc0aef78f661f81682ad397d477fb9591cafac
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/gateway_catalog.dream,vouy-dream-work/dream-trial/src/provider/gateway_catalog.dream,14281,e5029eb18fa0301248af51a391ef9fbdb40b30afafb07d5138f8aed42e59ef60
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/provider/plan_pause.dream,vouy-dream-work/dream-trial/src/provider/plan_pause.dream,1420,ad5c52d0e466d5b3d183be12b42ff5ddfa80279c79e53403b77371a16300a4ea
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/words.dream,vouy-dream-work/dream-trial/src/agents/words.dream,8724,4c5e7bf44d66ace775178548cbe20709396ccc0134053c6b8c14457586ab7e3b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/subagent.dream,vouy-dream-work/dream-trial/src/agents/subagent.dream,7117,54174a72dd3f20352d15d739ee8af8f940501e759bda24228734e4f455ebf5e8
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/request.dream,vouy-dream-work/dream-trial/src/agents/request.dream,12123,ed9973af33dfedf1406084e86487065f446beae0454f8a22986a42460a87906b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/team.dream,vouy-dream-work/dream-trial/src/agents/team.dream,21377,6318a4d9dec6a284d15c7efe6e01ac7092e0eca0d72fc673aa6f30800f9fa713
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/desk.dream,vouy-dream-work/dream-trial/src/agents/desk.dream,44030,a80dbce9ce54bd45febf373a45440cee61b96f3f6fc6916cd8ae2f1d5fad6fdf
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/team_test.dream,vouy-dream-work/dream-trial/src/agents/team_test.dream,19787,d3a2c73c688c10199222260326e1d228aa6d7aff48e054278443d5b60a23bae5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/models.dream,vouy-dream-work/dream-trial/src/agents/models.dream,4339,acdc756d690121477df5074c7e575e525d28caa2d4422ace4fc06d737ea07894
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/reports.dream,vouy-dream-work/dream-trial/src/agents/reports.dream,14161,c786fd06e75bd83d569a3ea5162e796f906425606e3449868dfd300d8321af0a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agents/profiles.dream,vouy-dream-work/dream-trial/src/agents/profiles.dream,17204,415558b7f2381e52e69ba3e1c63f2f750c08bd82da1fe953db680b7aa8fc126f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/text/diff.dream,vouy-dream-work/dream-trial/src/text/diff.dream,13459,b904740c86bd1073933cd4b7157bc5a2c1e3684a5d5c42b22e8e54f568c97a47
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/text/plain.dream,vouy-dream-work/dream-trial/src/text/plain.dream,4060,0f0bf4a181e24c18d77562bd25c9ff0be20e4015cc8e9077d4c6eb960a58102b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/home.dream,vouy-dream-work/dream-trial/src/config/home.dream,3006,1e77871251d51ecc1ccfd946bb4c1c4053f8bb245b55ec989c7af08fec668d2f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/keep.dream,vouy-dream-work/dream-trial/src/config/keep.dream,4268,4218a415dc1c9e59e3754404a16a8cbb41c582daf8f95680cb14187742b5e814
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/keys.dream,vouy-dream-work/dream-trial/src/config/keys.dream,10097,c550e1f5beddb970281efe548a881427a91d9324490e4e675a31fc4ab99f240d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/connections.dream,vouy-dream-work/dream-trial/src/config/connections.dream,36458,f24ddbb167cfd7a8fb7c82ffc4b5a3e8d6b3a036be752dbb7c73ba73abba7608
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/options.dream,vouy-dream-work/dream-trial/src/config/options.dream,22452,22eb5baeb412584799b7e47c408aaff527ee91616c9655ff7d61ee5295980afb
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/access.dream,vouy-dream-work/dream-trial/src/config/access.dream,14181,506cab985b448cd1af5bea622035027baf6f3d13122d65ae2eb22dfe45b62be2
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/tree.dream,vouy-dream-work/dream-trial/src/config/tree.dream,11533,ef553e9dccc782fa8336d562e658e1a57c5b5a410933c0a326a0eec5e0906471
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/store.dream,vouy-dream-work/dream-trial/src/config/store.dream,40263,b19a8e4026001c4a5790bdbba906b9519182e6fcc6a4c63059c4f690dbf45401
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/settings.dream,vouy-dream-work/dream-trial/src/config/settings.dream,39031,fad4fe86c272ade79bc72207370cf1f0855621bbf151a88f972ff9224c8c42b7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/command.dream,vouy-dream-work/dream-trial/src/config/command.dream,38754,c53237c55ff7b15d6611f700cb7ecfc7063c26771998753be5d76bc6e65af205
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/schema.dream,vouy-dream-work/dream-trial/src/config/schema.dream,29418,0ea0e58268f240b52827afb5ca6178c26d45a41731b49b1799a9c6e0981746ff
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/config/effort.dream,vouy-dream-work/dream-trial/src/config/effort.dream,2514,3f495e5f7109e03e141f8a7e511ba77c0bfa5f542fc264f64644c232fc8be386
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/strict.dream,vouy-dream-work/dream-trial/src/hooks/strict.dream,1978,9554a6ec73607efef56ffc9debd561905dda60da9dde9d32c617c135413ca0f7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/host.dream,vouy-dream-work/dream-trial/src/hooks/host.dream,16574,da3b9f848e25a4ca2a6db53781a894dff4592b5560d4321275ec175f95e8791b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/loader.dream,vouy-dream-work/dream-trial/src/hooks/loader.dream,11419,c76132b4cf6fe6ed184d15c10b5aba0ebc15b96ac75f9a0c0f02e80fa78a3847
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/flags.dream,vouy-dream-work/dream-trial/src/hooks/flags.dream,7080,42811f03ea9ab56f98397b662fe342d103d509c2d70086e553d3e060ecaf02e1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/event.dream,vouy-dream-work/dream-trial/src/hooks/event.dream,6026,e466dd8bc7453551b4d54bba00588a2a7d14ea75c6ade324773c978228297329
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/merge.dream,vouy-dream-work/dream-trial/src/hooks/merge.dream,9886,21b0c040b177b17be0f0fbd9393d7e16ac720bad2b48d3b50aad3e1c09c1611b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/regex.dream,vouy-dream-work/dream-trial/src/hooks/regex.dream,11251,921faf3835a67df8b13c9711c804d77cc0f5a2585bc420120fd0cbd56c742a31
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/answer.dream,vouy-dream-work/dream-trial/src/hooks/answer.dream,2572,3b2d42abf58df99d66ab97c86ba70ae3c761adf2797fc6c79bc70aa2854ae32a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/trust.dream,vouy-dream-work/dream-trial/src/hooks/trust.dream,15957,631be691399308f89a3316f2ab62cc8d7947cb26159b4c31004afe20bafc5dc7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/moments.dream,vouy-dream-work/dream-trial/src/hooks/moments.dream,20699,93b7d9f7706720bfd56d98824665b8f0ac224ac6b88ccfb56327acaa9042f7d8
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/shown.dream,vouy-dream-work/dream-trial/src/hooks/shown.dream,1264,8a7216ec2c795a866087d9010899eb9ea51eba56689363eca24e2b0f7fb6ecf5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/protocol.dream,vouy-dream-work/dream-trial/src/hooks/protocol.dream,14105,358849427a6aa88ff1b82f39a47f295472252ec10ccf62445a18bbff871147fa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/matcher.dream,vouy-dream-work/dream-trial/src/hooks/matcher.dream,4588,f7a1d6fee608503cb1f71db945eaf0a705ae4f55667159a6e8602723eb05d0fb
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/process.dream,vouy-dream-work/dream-trial/src/hooks/process.dream,5738,7e744f0f639afba56f793eec5d1f8c5dfc36498ba7338976e30c97973708c70a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/command.dream,vouy-dream-work/dream-trial/src/hooks/command.dream,29144,ac3da9d7f0ad69c148e785e47f25f5332678f4279db617a7df9d091cd0968bdd
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/config.dream,vouy-dream-work/dream-trial/src/hooks/config.dream,18066,57ffaa25c1a6a38799b0112fd4c573a86caef43134fda9eef1c417a6dcca79f8
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/hooks/limits.dream,vouy-dream-work/dream-trial/src/hooks/limits.dream,964,869273613dd3e63b1ca50e6e23e3c539af84ccabca8b12feabdf2bce86c5f60f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/woozlit.dream,vouy-dream-work/dream-trial/src/auth/woozlit.dream,23650,e817cf33d7bc726aa101efaa82a43b2d7ba40929bce537b1717090da0df5a548
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/keys.dream,vouy-dream-work/dream-trial/src/auth/keys.dream,1357,2f4078b0c73ccf85435205bd5d592ee4f5acfa221879ba55952189d156283158
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/subscription.dream,vouy-dream-work/dream-trial/src/auth/subscription.dream,19293,2533efb993a807650fe13fabcd9ce8b07eaed7b9c6cec92720fe1d051d4d9cf1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/fault.dream,vouy-dream-work/dream-trial/src/auth/fault.dream,3415,e2352a09fbdb5b1940ed57dd0ce7300ae22e0d729ef0230e512fdffaa10190b7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/access.dream,vouy-dream-work/dream-trial/src/auth/access.dream,5022,8c46c708aef924c82d5de88a71e30c75ee9549f4ff2110e76de7f96dcc7fc2cf
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/web.dream,vouy-dream-work/dream-trial/src/auth/web.dream,2465,bdc16633b892fe48372ffafb9829a4b7d334e68dfe368c52aa84caf7ab27282c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/encoding.dream,vouy-dream-work/dream-trial/src/auth/encoding.dream,7132,2e0209ddbd2b223c9586e85400d283939cb89b1b1f339e11401c2b2a11794df7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/fake.dream,vouy-dream-work/dream-trial/src/auth/fake.dream,1287,56bba899a87c756476985f1eba93893c510b95666b5a7442aac224305db6d708
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/storage.dream,vouy-dream-work/dream-trial/src/auth/storage.dream,9292,2760e16bad81a74d8a40cc021830deaee61a59e9f2d2f3b88b7084cdd40cc565
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/dpop.dream,vouy-dream-work/dream-trial/src/auth/dpop.dream,4068,f04509c937a475811349d936d80d16ab8c5e4032ed9b8f27b1832c2f1ed238ce
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/google.dream,vouy-dream-work/dream-trial/src/auth/google.dream,20824,7f5d9cb6a587bbb069f9f20a1f480595b9914ddf1e4a35fee6398066793b8970
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/callback.dream,vouy-dream-work/dream-trial/src/auth/callback.dream,6795,b1f1beb3c384f91ad304ad101cdb21476cbedfbc4b8ecddfd8f922f1fb74bcd3
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/google_store.dream,vouy-dream-work/dream-trial/src/auth/google_store.dream,7032,b475bbd5aff87944fc990a6638df95f4603ee92886b047a027f295c36d092a7e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/browser.dream,vouy-dream-work/dream-trial/src/auth/browser.dream,7732,15eba74783fb6e8056d07533337ed7022037a9cc226f1e8ef36def4c9004ccc7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/auth/revocations.dream,vouy-dream-work/dream-trial/src/auth/revocations.dream,13855,1ccc8104bd20e3d12c702d56303c66101d1de8c56ad41206d5723f8798966ac9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/holder.dream,vouy-dream-work/dream-trial/src/process/holder.dream,1078,13b7010fbb5c1609f087e8f77a6af8a0e3e868ff61c2daf019d0dee8ec784611
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/lifeline.dream,vouy-dream-work/dream-trial/src/process/lifeline.dream,1681,b2ef7470d347746d1c996870e7a62dbf6f0d89649f204b3e06684f97382bd14d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/uncut.dream,vouy-dream-work/dream-trial/src/process/uncut.dream,634,a2f9a91ef2199fa617ca4da7e3824b09fcdac99f41ce5d8f90eae257f2100aca
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/desk.dream,vouy-dream-work/dream-trial/src/process/desk.dream,37212,117e3d227e0bb6c1afa4e345502037c0574798d42487142451c9fca4559fed80
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/guard.txt,vouy-dream-work/dream-trial/src/process/guard.txt,543,a5665cb38ab5e5cd509a4235dab6b7a24b4d37d772c4f2995ef7dc332a8695fd
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/screen.dream,vouy-dream-work/dream-trial/src/process/screen.dream,11037,acd862f7efc3aa027dc3b8e8a28d688b828591c083fc46cac59bd32014c02cca
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/startup.dream,vouy-dream-work/dream-trial/src/process/startup.dream,15110,7a91eb23a2a0d4a6992aa32a0b628a9d2cf8b1b845e7f8f39eeed316b7cc3135
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/launch.dream,vouy-dream-work/dream-trial/src/process/launch.dream,5511,2ab4ad853e4f212378f6ae1270e022d1e2b9c30c75a3899b58468a414f74f557
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/group.dream,vouy-dream-work/dream-trial/src/process/group.dream,6391,ee8c7b6c92a2de3798add362255922498a6a6788ffc6a06978f6f7304395b48a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/capture_bash.txt,vouy-dream-work/dream-trial/src/process/capture_bash.txt,986,0f6a3bec90f66f254bf59b8809dd9ba6f7fdbe2f261c8a77b27fae2271f309d1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/replay.dream,vouy-dream-work/dream-trial/src/process/replay.dream,4633,7df666c74ef3d2312528480955e7af7effb93d19fb116f94817044a6ee0d9125
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/process/capture_zsh.txt,vouy-dream-work/dream-trial/src/process/capture_zsh.txt,1292,4dc6ea4509e14b734fe668dd00688043c422b4bb6eedc44230ca24c2e21e6d4f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/route.dream,vouy-dream-work/dream-trial/src/agent/route.dream,32462,b4c19a57cd807f1fd09982b94a9c58613a0c92d65275feafc6dbb3377a830341
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/sight.dream,vouy-dream-work/dream-trial/src/agent/sight.dream,10870,cf880e5b23e81b28e5b6cd87867a2aaa47096ab382648f6794d74f36cfc31708
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/effort_updates.dream,vouy-dream-work/dream-trial/src/agent/effort_updates.dream,4398,14139895eb0d2d59a4279d9259ff268f6f9dda418e4806e4c1454eaf343fe265
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/context_rules.dream,vouy-dream-work/dream-trial/src/agent/context_rules.dream,29620,88b764513299b242053fc0cb61c74acf5f7d47577d1e522cf3e9d57785cc75fa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/talk.dream,vouy-dream-work/dream-trial/src/agent/talk.dream,40715,8416cccfadab151f98229d9830ac9667813cf9b2bb9a6a308f469202ca8a5181
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_lint.dream,vouy-dream-work/dream-trial/src/agent/compaction_lint.dream,17898,64742eb6a084f894e4f2c27eeea54cce3bf58f290bcae4ade5d99ee2e027eef7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_window.dream,vouy-dream-work/dream-trial/src/agent/compaction_window.dream,12685,f40cd05c8f60cf7ac747fc27782aee7753fde42a2551c51611d6d329a6681b7f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/turn.dream,vouy-dream-work/dream-trial/src/agent/turn.dream,39726,122f9da87a5e5c24de51b6b68c820e5f88454f53f4e75a8323f861b53b0350e9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/rule_limits.dream,vouy-dream-work/dream-trial/src/agent/rule_limits.dream,911,11f6fbeb74c4dfff7526cafcc892d94cf28370c091fb8fe925d0591b3b801083
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_turns.dream,vouy-dream-work/dream-trial/src/agent/compaction_turns.dream,19666,86d5a035350b1d2cb270388c57ae81928eb32bfb4b873289f1b37abb288feb1a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_checkpoint.dream,vouy-dream-work/dream-trial/src/agent/compaction_checkpoint.dream,27626,d63ef430ab77eb499cf681b7840f6a765d0793e2fd94ec8977127585d2e8211b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/record_store.dream,vouy-dream-work/dream-trial/src/agent/record_store.dream,3241,e9f8d5e7e9aaea7e5d15ee98e4e219e3acb41af64830affa29c421e58820a6ed
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/title.dream,vouy-dream-work/dream-trial/src/agent/title.dream,9384,5914ae38a340150bd6a38774095670bcd39ada8cb5c91e16326c1203c0cdd2f4
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/context_text.dream,vouy-dream-work/dream-trial/src/agent/context_text.dream,4151,e25327d79bea28fcd0f0830ad42f735ed89cfc6cc8dde1d0c55e7e9196f04e59
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/model.dream,vouy-dream-work/dream-trial/src/agent/model.dream,4621,39a8aea3f41d7dbc11911be2277209a6c158ea77574be190939c8cfe8989d0a6
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/hooking.dream,vouy-dream-work/dream-trial/src/agent/hooking.dream,6473,1371895da2fbab5e69ef42c5d58863d6a2d944394b3b8dada2e191921040673e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/estimate.dream,vouy-dream-work/dream-trial/src/agent/estimate.dream,6636,ceeb1dce69c002d6587263283390b5694040b27243b33ffa8f647d52f6e70ec9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_ledger.dream,vouy-dream-work/dream-trial/src/agent/compaction_ledger.dream,31998,e93e30da9b9f5cf0d4071ba9660e2b8a0e6fcfa086427674778e97b1386902cc
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction.dream,vouy-dream-work/dream-trial/src/agent/compaction.dream,16913,a0d008e73d67df85fd1b2420734ec7a5e900fc6b85243b38b75528938c8fb49f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/bound_thinking.dream,vouy-dream-work/dream-trial/src/agent/bound_thinking.dream,4095,b1b8eba1c5d1b513c770a03124249f638371587c45937474672b868cbcaad087
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/rule_stamp.dream,vouy-dream-work/dream-trial/src/agent/rule_stamp.dream,869,65e31ea678278f6094ae1d3c97f2c996a243f2fc5fec40b741673bad8d5cffda
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_notes.dream,vouy-dream-work/dream-trial/src/agent/compaction_notes.dream,37385,9e33d94dd5e87ec25465c748933f8c8c72c81a2d1cc679d963873930d1d12694
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/call_log.dream,vouy-dream-work/dream-trial/src/agent/call_log.dream,8725,a6fd7d29e61cf06b6bef381d20e83408c2937027bb731c81c6d6064c778be659
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/compaction_records.dream,vouy-dream-work/dream-trial/src/agent/compaction_records.dream,5110,a049134c2b0b7a7e284abb6da964c9b02308a941e7c434b5fbc699cc67b6acb4
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/record_search.dream,vouy-dream-work/dream-trial/src/agent/record_search.dream,13411,e495847a55620b0f3923f7d9cc152229573ad47cfb6a29e5d1c3c95236fef4a7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/context.dream,vouy-dream-work/dream-trial/src/agent/context.dream,22539,babcd8cfa8ac46c189a5aed9a3d01d478dd72f04b1718247bd86e13ee45b802c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/context_git.dream,vouy-dream-work/dream-trial/src/agent/context_git.dream,10060,8adc1c463dd41eadff2848244bf58f4c7d67f638bc3aa48fd6b7c1824cdb181a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/agent/file_use.dream,vouy-dream-work/dream-trial/src/agent/file_use.dream,2835,937f4ecfa3fc9e380c1c41f40aac288e68ebde548c0f9cdf9b4ce84714258c56
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/main.dream,vouy-dream-work/dream-trial/src/main.dream,5422,11800fe9c3c4737557797a9e1aeea7d6752b10b91730394915d80e2ebdddbe72
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/server.dream,vouy-dream-work/dream-trial/src/acp/server.dream,61102,626592170e7dae1e281bc39b220b696debd1aa683ec4e972c3ed56f37ab96495
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/nursery.dream,vouy-dream-work/dream-trial/src/acp/nursery.dream,16527,118bab785244ebfe0052a06551c1561fa4d4590f3613ef3645b77c6fee590de4
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/slash.dream,vouy-dream-work/dream-trial/src/acp/slash.dream,1864,8f58e0761c4f5ad3cabf5daf9821728724032f0e7f52878f9ea185a6e02341cd
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/client.dream,vouy-dream-work/dream-trial/src/acp/client.dream,595,9da363651edb0761fdd819006292e764b5fb2689d7f5b4860ba3dcf0379e9a1c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/host_tools.dream,vouy-dream-work/dream-trial/src/acp/host_tools.dream,8044,2fb8b556a2c3bb19178dfea65081ce780ca10df43ced339a5940434c35cf1c1a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/hidden.dream,vouy-dream-work/dream-trial/src/acp/hidden.dream,22195,4a2ad3b612ef9bee6cb43fd686590bbf68bf89144a5ce4bb8713452049d5371e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/gate.dream,vouy-dream-work/dream-trial/src/acp/gate.dream,15114,061655b5113c71ff8dcfc847c56bfce1703849a9fb4885099ca4a2ee5b5faaba
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/prompt.dream,vouy-dream-work/dream-trial/src/acp/prompt.dream,45809,824db76244a6cab18d59e4d6fb7e8f8ec707b6519a51df8f1ca81e094a6f651b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/server_questions.dream,vouy-dream-work/dream-trial/src/acp/server_questions.dream,5276,1eb5720887656ab33cb31246a7ba49b73646560fcbb6400d9a1ad02fe571c193
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/wire.dream,vouy-dream-work/dream-trial/src/acp/wire.dream,5899,0ad03d659bfb66483a8fd6f0698a0c9642d47b5826352d8b86c79318e1100cfc
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/updates.dream,vouy-dream-work/dream-trial/src/acp/updates.dream,7555,a83c050d67470f5a92b4f5adf0589728d5b7538339579b41351e7c5a695240b1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/compacting.dream,vouy-dream-work/dream-trial/src/acp/compacting.dream,7983,a1357c040fc6b161b0078e269883c817b2da0baa9b34213342196c109e13b94b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/command_calls.dream,vouy-dream-work/dream-trial/src/acp/command_calls.dream,25749,e7b24a7967e6322485317b3e476f48a864b7fbf558623201dc0761c5a3e4175d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/servers.dream,vouy-dream-work/dream-trial/src/acp/servers.dream,4331,54ab07495e82bafccd05c6332283727dcdd1b65d1bee478715baf2c3c9bd4559
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/asking.dream,vouy-dream-work/dream-trial/src/acp/asking.dream,27840,941571fbf496aa29ce5cfdb5a7aaa833a43c7864f50d7b3a16db065a31064702
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/cell.dream,vouy-dream-work/dream-trial/src/acp/cell.dream,2157,7c92266b71a89a17cc3521d936481caf628158f8af0aec9a4a73c112b01d455c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/review.dream,vouy-dream-work/dream-trial/src/acp/review.dream,7488,e34a38628203cd1c119e1dd53bb8ea2d0d5a8b8d24c3c9c6b8eb15745656b7f6
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/acp/blocks.dream,vouy-dream-work/dream-trial/src/acp/blocks.dream,5033,5db55c0f6b950de35a324637bcdfd19ecfd8f100c6cf1cb134bdcaccc35ba96a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/journal.dream,vouy-dream-work/dream-trial/src/session/journal.dream,32165,a716eeb0b3cb675f8a99c8b9dfc95c376e203de34f5fd92f5d9e5e2d371c4f3a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/recovery.dream,vouy-dream-work/dream-trial/src/session/recovery.dream,2763,c53da6285a8f72c60bd9d790ecba226906405e0224da87b033da1c635033996c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/files.dream,vouy-dream-work/dream-trial/src/session/files.dream,8138,b3d8e8470c2eefeab706c09561ec196f5d1cae4846bfa59d5947654f0745d1bb
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/pages.dream,vouy-dream-work/dream-trial/src/session/pages.dream,19972,b185b5f5ecfe621ddfa4d483bb663c19a375ceaab404185b3bd2cf144f3bd817
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/locks.dream,vouy-dream-work/dream-trial/src/session/locks.dream,1906,54bab31aa58fd98d0738591a474714de5ee44d6533b3a5d639f4ca7d75afac5e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/steady.dream,vouy-dream-work/dream-trial/src/session/steady.dream,1486,04e8d98a7d207a93ab9e46465eb6ae71af4969dfcbc74d7be2a333501efd9008
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/lines.dream,vouy-dream-work/dream-trial/src/session/lines.dream,10875,c46989fe2483f2ace1af604cba5ae8f396c6e2e8720ca61ea06bcdd1c3b68ddd
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/catalog.dream,vouy-dream-work/dream-trial/src/session/catalog.dream,15971,dff4f10d0aac7656861a6063cc2ad67066c6a768ee319b15511d611148e4c7e0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/store.dream,vouy-dream-work/dream-trial/src/session/store.dream,50520,6d548ccb4bcf6cda68a642c934a5d1c511028b02997e71355caa86cc2887e12d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/fold.dream,vouy-dream-work/dream-trial/src/session/fold.dream,24746,548c3e5bcab2b482ae1cf739c05188ae167a84c05af994d3c6e29e8ef27ef041
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/language.dream,vouy-dream-work/dream-trial/src/session/language.dream,2617,83ac49dd4ec78bad11595237796b7c72eef47bec5879ad401cbcb7394bb75a7c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/replay.dream,vouy-dream-work/dream-trial/src/session/replay.dream,38821,48c0d089f46520b5cf33414d68598ab6a1fc50a1de974e416426d005ed74f98c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/session/log.dream,vouy-dream-work/dream-trial/src/session/log.dream,9968,084c55b88913df8e18cdd4baada51d3ea3f149b14f4a58a6edb91e2d31f1d98b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/login.dream,vouy-dream-work/dream-trial/src/cli/login.dream,14263,738469ebd9cd906667dc1fbb8aa0f6202b2e4970050310d4206102cfb6e64b09
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/health.dream,vouy-dream-work/dream-trial/src/cli/health.dream,43016,84650ba52ad871020bd0c634e9ce634167f217748dc99ca05da70aa81d14c09d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/arguments.dream,vouy-dream-work/dream-trial/src/cli/arguments.dream,5941,9cb679637e7e3803aee23bb87a576c6f8ff64d06a60b5e98bbc3d92c76abff9d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/crew.dream,vouy-dream-work/dream-trial/src/cli/crew.dream,13462,3c82ae9155b9b1c0858f857bc11bbbd86b9ad10e45e6bdab991e320ae4452e80
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/extras.dream,vouy-dream-work/dream-trial/src/cli/extras.dream,7230,c42be83afc84f0b1776c291e0e8e70d687567dca9bb3296bbb6e145eb66cebfb
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/ask.dream,vouy-dream-work/dream-trial/src/cli/ask.dream,41410,1b279270d89ed17714da30fc79914e2754b6af84ffffc8076254d3647ed21574
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/mask.dream,vouy-dream-work/dream-trial/src/cli/mask.dream,7421,b11bed08133b2ad8c7371fec3118a182c8515b0e8ef89b76cbc6694e66fb394e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/desks.dream,vouy-dream-work/dream-trial/src/cli/desks.dream,543,ca2d0ac853007d0990dd45bc1f9509a5a741cfce426bbb3831ae1c4cca1242b6
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/transcript.dream,vouy-dream-work/dream-trial/src/cli/transcript.dream,12588,5aeef82c77c6cfe29ffa91a7b39621df9b69fe8b57d22415558583be2f3dee62
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/drafts.dream,vouy-dream-work/dream-trial/src/cli/drafts.dream,9013,b93cd8dbbbe70f127e589e76f5161e52f943aec468bb605baf4cb1378bfe609b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/launch.dream,vouy-dream-work/dream-trial/src/cli/launch.dream,16666,7a60dcbb30b2d4bb14871e2f23c1100a6327ce1709446dabae3ee03c0ff50a44
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/command.dream,vouy-dream-work/dream-trial/src/cli/command.dream,7543,e08b8c74f3dc1eb0bd533e84c67db52f4f08c7b0fc22e1caed28a9e8fb476a9c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/saved.dream,vouy-dream-work/dream-trial/src/cli/saved.dream,17895,adab9d548ee26c3ab06c0db64b09a8bd3f3ef38510b8743b04db1bc72777f99c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/listing.dream,vouy-dream-work/dream-trial/src/cli/listing.dream,16502,2009fda4656e91394970c2173b54609b7f162ba51706002f792ea3e071708f53
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/folders.dream,vouy-dream-work/dream-trial/src/cli/folders.dream,6922,811071264262e732d2b172b91bb33a7965ca8c6b37e6a6d6e61353b29d6291fa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/choose.dream,vouy-dream-work/dream-trial/src/cli/choose.dream,23068,511a495619b58f4366ea29b634950d9cb54f42175a4dbd7c7e6669383508ce19
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/cli/theme.dream,vouy-dream-work/dream-trial/src/cli/theme.dream,8089,2400a76b0816b5dee1a0bd4e51cd6bb6ec082054008b876873d44f829861faba
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/monitor/zone.dream,vouy-dream-work/dream-trial/src/monitor/zone.dream,6898,7642ba16261fc40ed5d9810263a6fce1bf7f7a19976d2d370ed223491ff44f60
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/monitor/schedule.dream,vouy-dream-work/dream-trial/src/monitor/schedule.dream,3228,7c48a7242fade61fa5cc332bed10cc74f23dadd8974b887c2b1915caa4d66abe
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/monitor/command.dream,vouy-dream-work/dream-trial/src/monitor/command.dream,3709,07fa839d3ea11c2aa3a26376798658efe3ef3214168fc178fcc4a642b254be03
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/monitor/tides.dream,vouy-dream-work/dream-trial/src/monitor/tides.dream,14356,79f03b71d7ebafcdf23fba67d2e4bcc3d3429ba1f0420e70342d55e7669422f7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/windows/programs.dream,vouy-dream-work/dream-trial/src/windows/programs.dream,7493,0df790411948f6517f5962915e30c71fcbf9ce136c373bcd393ab39a2168c5aa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/windows/description.txt,vouy-dream-work/dream-trial/src/windows/description.txt,715,ff3711a633ec6e5538984a8dc70a966f9a3362c7079561eccf3fbb9cba8697af
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/windows/place.dream,vouy-dream-work/dream-trial/src/windows/place.dream,12108,2a5bafac842d7928f66fffe7e75fd8b5e3374de8703b5474be7d7cb2ba58cc1b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/windows/process.dream,vouy-dream-work/dream-trial/src/windows/process.dream,8924,efb2c5e99521f5aac46a9a6202298ce5f66065d4155bc30b5cff450ad6583fd2
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/windows/patience.dream,vouy-dream-work/dream-trial/src/windows/patience.dream,2225,70f7a1ff8ba7675804ebf6b09d2087b6b5c7c9bbb261deaa3d06b4022086571b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/dream.assume,vouy-dream-work/dream-trial/src/dream.assume,2982,093e3494f405a6bedd6013d81a0cb698ff40e29af3adba1a78ba75192c2daca1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/vision.dream,vouy-dream-work/dream-trial/src/tools/vision.dream,16800,35379416e3ffe8440d8db3fbb20299136c3bdd68de12535bb862394d88c53a3c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/markdown.dream,vouy-dream-work/dream-trial/src/tools/web/markdown.dream,12230,3a48dd324be53fce325be3357dfdeebdac25fb84112745d9fc6c3ae92948df1a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/words.dream,vouy-dream-work/dream-trial/src/tools/web/words.dream,9653,85645ca1fb050d737391feefde7e458176bf42793e95bc463718cab5a82b886e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/search.dream,vouy-dream-work/dream-trial/src/tools/web/search.dream,14232,6e1109a46bc962d8d89cfada043c742a2a0c2e2f7f6f908154ca6d7e6bfc8250
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/pages.dream,vouy-dream-work/dream-trial/src/tools/web/pages.dream,4292,142a1c89b5de22ca87f6f4f51e4e23a157f95d1d95a708bd54d901ee767332f2
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/fetch.dream,vouy-dream-work/dream-trial/src/tools/web/fetch.dream,27868,a0e74310a504bc2da260564d9f242fcf871ce67e3dd612ac8d6e729614d8cc9e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/reply.dream,vouy-dream-work/dream-trial/src/tools/web/reply.dream,27290,e71bff2f4487a525e69153098480c6e12d72c047669d6efcb2c00efc911c866c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/address_rules.dream,vouy-dream-work/dream-trial/src/tools/web/address_rules.dream,15415,3ac6f412c3acc57dfe28ca89e1103e9cc6ef89ddcbc78b1b89b6e5569568e207
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/shown_url.dream,vouy-dream-work/dream-trial/src/tools/web/shown_url.dream,33221,807f217cfe23c631d43cdbb0cc26c72330c6eda49714293f5c1b93d0a13fd75d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/web/search_card.dream,vouy-dream-work/dream-trial/src/tools/web/search_card.dream,2203,3acda279a7c8a78894ac944e67ac0e3457f9e75384aff1206770e32a3fe31e7d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/trouble.dream,vouy-dream-work/dream-trial/src/tools/trouble.dream,2877,1a006025b6df49d9f3014139c529a274469535f91f6b05c6bf9c71fac7dcad0a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/ignore.dream,vouy-dream-work/dream-trial/src/tools/search/ignore.dream,8759,fe188e2957c4792f4d8880e4f780e2970e12e2d9df2c8f8096a4d1df5691d34d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/words.dream,vouy-dream-work/dream-trial/src/tools/search/words.dream,4161,08f96e328099efba7471bc6bb03a3b249339df126e885be705ebccd6bb0574b5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/safe_git.dream,vouy-dream-work/dream-trial/src/tools/search/safe_git.dream,9321,e205322d76ffbfe95d786e89150e8044362dc8f59594a80fc5b0c575708596cc
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/git_index.dream,vouy-dream-work/dream-trial/src/tools/search/git_index.dream,8035,eb1fa5c66593648f2cf44ac4080a677b7310870498001811755b9058cda0eb85
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/disk.dream,vouy-dream-work/dream-trial/src/tools/search/disk.dream,3863,79475848bad44e28d0616edb780dc69dadec7a5592e320e7bb4395188bf81599
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/arguments.dream,vouy-dream-work/dream-trial/src/tools/search/arguments.dream,4300,f6865fa0163597f497e9d52392d179f635866443ea67fcb92b06ef426bad7aff
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/glob_files.dream,vouy-dream-work/dream-trial/src/tools/search/glob_files.dream,9299,129ca708bc46eab26d23aa9e9d5e0792fdad3e9d31ef2f15984c0aea49c6efe5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/lines.dream,vouy-dream-work/dream-trial/src/tools/search/lines.dream,4264,c43eb1ed2dffd228e58509d6adb7bcfdea197e364d069da11d577b7de46c5625
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/git_history.dream,vouy-dream-work/dream-trial/src/tools/search/git_history.dream,8303,b259ee26f519172825c70c3870c02d356e9325b8728edfffb5a5f3252b8920a0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/wildmatch.dream,vouy-dream-work/dream-trial/src/tools/search/wildmatch.dream,10761,67a4d3240127c165de74e514cc2c2e01c32bbd1b7da24d00623f1737bb789fef
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/grep_files.dream,vouy-dream-work/dream-trial/src/tools/search/grep_files.dream,18245,ecde4eb38fda02baa3aadcb200c49f68833b819f99be9ed206b48d66a8724caa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/json_document.dream,vouy-dream-work/dream-trial/src/tools/search/json_document.dream,15912,7379e10da4bcdc0081b397754eac4ce8009c400189dd6b64b7d9b39e327cede5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/diff_files.dream,vouy-dream-work/dream-trial/src/tools/search/diff_files.dream,8592,a01f8a3ff33e2ab09d8e9ec8df6ea209155fd4630865e4095474fcc72e797d68
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/git_config.dream,vouy-dream-work/dream-trial/src/tools/search/git_config.dream,24071,b378ec2abe51629496735c939ab8454ddcbc04d96d2ad21584fe4b0e51fc8222
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/symbols.dream,vouy-dream-work/dream-trial/src/tools/search/symbols.dream,13990,ffc2a31a40b69cb664292258be4d5a70fd37ab5287d8d2983629ac7a68711531
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/pattern.dream,vouy-dream-work/dream-trial/src/tools/search/pattern.dream,21287,869fd4b4fc0d7e69a5c7907e1f3b140ad36b1ae116d2c11532368bff435cb473
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/repository.dream,vouy-dream-work/dream-trial/src/tools/search/repository.dream,7216,5ee0acd206a3127fdf96710fbfa57514247c14c531e5f09b7d586f29ea27f24d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/places.dream,vouy-dream-work/dream-trial/src/tools/search/places.dream,8581,28168eeb09b925351e2da0d8a2009b850ccadb228660d6c222ab5572b51686f2
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/listing.dream,vouy-dream-work/dream-trial/src/tools/search/listing.dream,13699,f3aef86edd854fa8ccbe48e7e91ee58855ca74f3f90847b6eff0e928ca86c3b1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/file_outline.dream,vouy-dream-work/dream-trial/src/tools/search/file_outline.dream,4116,bcd5882f40090df492907b7f108900af18e622f81d6726eeea14814563d26a6b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/json_query.dream,vouy-dream-work/dream-trial/src/tools/search/json_query.dream,10094,04be9c9d2c9da89247ed5fa0318f402edd4d9dc8c1e22dd3e7ed522fcc37fd9c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/regex_search.dream,vouy-dream-work/dream-trial/src/tools/search/regex_search.dream,12943,d7be71e09cb1b42bde68f322350fb12367d65d3a802a9cb9cc195b7ae59ffe99
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/folder_tree.dream,vouy-dream-work/dream-trial/src/tools/search/folder_tree.dream,5543,d37378c4117988dec4f83529c7637b8372dd06e7ee33d87db0a1dfec618d47a4
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/glob.dream,vouy-dream-work/dream-trial/src/tools/search/glob.dream,3210,7b19a532e9c88a14052c678df8bb6f355713f3c70055c01c2e3c61d041dd62e8
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/search/find_symbol.dream,vouy-dream-work/dream-trial/src/tools/search/find_symbol.dream,8989,8b126944b5700e7b3a59bbdb0338683f0350342b47a02a860a14ce0d56d5b256
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/shell/description.txt,vouy-dream-work/dream-trial/src/tools/shell/description.txt,709,a1f098a31b7682b1af71cd4fc972e440752ffb9959ee7257b7531a461803f25c
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/shell/arguments.dream,vouy-dream-work/dream-trial/src/tools/shell/arguments.dream,27155,2e98184950d40dd1fce888de94339bf27ebb6cac09d5a427c560ea80bb365ffb
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/shell/monitor.dream,vouy-dream-work/dream-trial/src/tools/shell/monitor.dream,650,7df15a76a8284076aca0211aad8cf7de2c97bbc90fbbb7143eaaf68ce48de330
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/shell/shell.dream,vouy-dream-work/dream-trial/src/tools/shell/shell.dream,21314,35a642129435df47150ec0218aaa60f04a48ec5871b5120459325623509b0fd1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/shell/report.dream,vouy-dream-work/dream-trial/src/tools/shell/report.dream,14686,f708acfd24a0beffa998b580c9a3e54c8ec20a14eee290ffda0a932ef02675ab
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/shell/schema.json,vouy-dream-work/dream-trial/src/tools/shell/schema.json,1592,8a62f7368c29ac7a77019b0d40c5a335462aad84c69d6c017eccf1b55d27e0e9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/toolbox.dream,vouy-dream-work/dream-trial/src/tools/toolbox.dream,30879,b6d2946cede311e8fcf7bd6588ff85106fffca4f685c401f70782480051ac307
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/saved_search.dream,vouy-dream-work/dream-trial/src/tools/saved_search.dream,24781,b962b56d53eb169923565a982c1d2b69659be1192a2c92c3f4d36f914927230b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/result.dream,vouy-dream-work/dream-trial/src/tools/result.dream,29363,aaef6612d4a1dbd928aa6f71ccbb4df32f3c06be2660bdb9814eae21ce09b394
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/picture.dream,vouy-dream-work/dream-trial/src/tools/files/picture.dream,12259,f49ef9eeaf98488147dba7a0380413aa200a91236c4a8d7756edf69f537f5ff2
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/repair.dream,vouy-dream-work/dream-trial/src/tools/files/repair.dream,17150,3ae641425d88401060f987b413722c788367a3bddc628008cd13ba1568ddc0bd
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/target.dream,vouy-dream-work/dream-trial/src/tools/files/target.dream,12451,aef74b3c7c661a1966a6c29cec5c4bfb0f183d5cb72604cd575d037b3bd9661a
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/arguments.dream,vouy-dream-work/dream-trial/src/tools/files/arguments.dream,10707,10732cc2a3942b63d9995cac4139b81ce527353778f246927bf88abac8383b2d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/commit.dream,vouy-dream-work/dream-trial/src/tools/files/commit.dream,17529,0d89b17af8cc065fb856577917be4de059915799b694ded8e1b1ec09398d4512
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/write_file.dream,vouy-dream-work/dream-trial/src/tools/files/write_file.dream,2695,133659b16f164d851a8aaeb24cc3445c5d19a1d59e2bcb02ebc5f07a2f7e689f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/edit_file.dream,vouy-dream-work/dream-trial/src/tools/files/edit_file.dream,4011,17213e88a29fc1a9272de9538c47d6f31438660fab536453a83aac0aaccd07f1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/card.dream,vouy-dream-work/dream-trial/src/tools/files/card.dream,3664,62e52761ed4e08aa841aa6418619dcde721bc476bcf8cfbaec89438d2e09f5c5
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/matching.dream,vouy-dream-work/dream-trial/src/tools/files/matching.dream,19652,bdb3d78c20b2513da2399e139abde7c8c0f4c692f0d5085e7dd49ed719ce5462
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/change.dream,vouy-dream-work/dream-trial/src/tools/files/change.dream,6730,bc627c06b4890240a0e47d7c3eda5a8ba0cbe3a09f7a145fc480d8cd7e283691
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/files/read_file.dream,vouy-dream-work/dream-trial/src/tools/files/read_file.dream,14154,b4a4391a9c2113a0b855eb0129e2093b85cd8fda081fd3d9497c60b582901f33
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/question.dream,vouy-dream-work/dream-trial/src/tools/question.dream,20013,27d4442d6e5baa39cc89b1c2e3cbdfd23c1fdf3dec7fe00025e9093cb95ec968
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/plan.dream,vouy-dream-work/dream-trial/src/tools/plan.dream,8764,5b462d4683720e87ac76fde4b32b568bd3c74a61c0430c5470e4896d4c4345c9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/tools/registry.dream,vouy-dream-work/dream-trial/src/tools/registry.dream,18165,b3b9c0e85fe78004d79882c7f7a62fa3b317dab4b3a5d17990a59149ab0b64e0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/toolkit.dream,vouy-dream-work/dream-trial/src/core/toolkit.dream,2258,8165a33016e6e86e84082f4c4d12b4a51767b9159e9d240df2b5e3b4f1d076f0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/scan.dream,vouy-dream-work/dream-trial/src/core/scan.dream,1795,3c6c6ea990b95f286851d8b0c8cfc5500fb338c3290986f820c4ad1eedfb55ac
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/wyhash.dream,vouy-dream-work/dream-trial/src/core/wyhash.dream,2313,f5a5d9795eae4f5856ad48474f50897423ba0988830af8a2338fbe96471622e0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/digest.dream,vouy-dream-work/dream-trial/src/core/digest.dream,7724,c10fc17bc465cebb25bbf52557982dd46eeed11c991c8e1b268077de51718f72
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/conversation.dream,vouy-dream-work/dream-trial/src/core/conversation.dream,2372,744981cdd180a9734683de57dcc1d28e6ecc0f4e778443ba3804967403639885
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/system.dream,vouy-dream-work/dream-trial/src/core/system.dream,6366,83f8d7935c0d87604fbad04fdc6fdf015119fbbf38a2412f0320aabf93b88fd4
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/core/memory.dream,vouy-dream-work/dream-trial/src/core/memory.dream,1938,0ca6122ab88066df946538300832240dfe695e24113f1120dc1de0cf8838260b
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/dropped.dream,vouy-dream-work/dream-trial/src/mcp/dropped.dream,7562,3f5669c99b267c9f9961cc12981d09006e8584b4c182750a96150681fe394496
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/login.dream,vouy-dream-work/dream-trial/src/mcp/login.dream,27372,ee1e0993e25ca5d3d0a66e232e0efb10416742c4ef5340db4a9877e189b4abd1
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/form_pattern.dream,vouy-dream-work/dream-trial/src/mcp/form_pattern.dream,13100,0287e3d02ed78531c40aa3db30971b7be048e6848254ff4fa2cbaa306c1d0ade
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/words.dream,vouy-dream-work/dream-trial/src/mcp/words.dream,2651,51d3aab07216706014ca8c8328173df7c23602fc2e8b506cd38b7e1aaf6e99d7
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/post.dream,vouy-dream-work/dream-trial/src/mcp/post.dream,7708,e6722d05498095893fe37fc0a6f52327f79572ac1792c5d365e0542ecfefcc52
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/host.dream,vouy-dream-work/dream-trial/src/mcp/host.dream,50179,3c5daed14716dda066ef4a1739fba70df387bb78c7f4eb28a2128a7b756e5e1f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/names.dream,vouy-dream-work/dream-trial/src/mcp/names.dream,3392,c310f25e1335123eb0afb968dc6949d2338103ac2b27ecd751af880b20312223
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/asks.dream,vouy-dream-work/dream-trial/src/mcp/asks.dream,3185,9754929743131b604f3428fa4a1e1f1a6cd7e648f60a398aae7522d90a713e55
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/search.dream,vouy-dream-work/dream-trial/src/mcp/search.dream,14535,3a8905cc51fccee195f83df34e8cdd6815b14a6fe5025250027f8cfcc627f0f0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/rpc.dream,vouy-dream-work/dream-trial/src/mcp/rpc.dream,6659,1c60d512a08a4cd929202d7dbcea1f4dc54929ed3bee9e1628dd0660f610dee9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/letters.dream,vouy-dream-work/dream-trial/src/mcp/letters.dream,10974,c5abfb0ecf4fbfcad62236cd1e9e955935f3c3799ecf44b788630cb8e416168f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/hub.dream,vouy-dream-work/dream-trial/src/mcp/hub.dream,24450,8cb8162dcb58fc449fdd03ada00bae4e1eabfe12e58aa5c420955a1865e311f3
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/result.dream,vouy-dream-work/dream-trial/src/mcp/result.dream,18518,3bfea3c0e796c4c6db32bbf1ac56100a6d270afceace101d3240e318c0d5f58e
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/stream.dream,vouy-dream-work/dream-trial/src/mcp/stream.dream,2340,5014f37a88a76969c6cfeaa522c9bbb24cf111fdbe2aebca6919595b5d464d44
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/guard.txt,vouy-dream-work/dream-trial/src/mcp/guard.txt,583,8d3beea9cdab4237490354bd3d19f11b066c361181c778dc2133278b327ecf97
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/url.dream,vouy-dream-work/dream-trial/src/mcp/url.dream,10130,b26127ea377cf424d13f44c47a07a644c7947445ea20fdd0799762204111f079
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/door_folder.dream,vouy-dream-work/dream-trial/src/mcp/door_folder.dream,5209,03311cbcd3c91be74cf876d0aa0a9816bb49488938c4c792c70314c36d106566
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/credentials.dream,vouy-dream-work/dream-trial/src/mcp/credentials.dream,19496,b3efe42dfb43bb497b7fdd8191cb6f79a447dd4d2de29fb200cb56fbaa842039
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/call_texts.dream,vouy-dream-work/dream-trial/src/mcp/call_texts.dream,15812,ff1bafe931944346c766d0cea15d17a61edf841961c547af643164dd968cfb0f
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/form.dream,vouy-dream-work/dream-trial/src/mcp/form.dream,31307,7a459ca7407f8b150b63faf133baf30794e3addf58ac060a95e7add7382dac0d
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/edit.dream,vouy-dream-work/dream-trial/src/mcp/edit.dream,12786,567be4fc59b86dc4d8cdda62627614fe466f0865c3d1faf157d11f974054cbf9
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/tools.dream,vouy-dream-work/dream-trial/src/mcp/tools.dream,10302,f85bd3c747c9055c8f29b673ee6e089b813c91d20c43916de96a6f69706978ab
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/transport.dream,vouy-dream-work/dream-trial/src/mcp/transport.dream,12610,f6390ff518b8e3917f5870b16c1c5e700b77897f9165f4d0f36b9557608d3911
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/config.dream,vouy-dream-work/dream-trial/src/mcp/config.dream,36310,361563c0790deac8f2e437b2bbbdb34153425131cfa30765b94f16255b52e2fa
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/verbs.dream,vouy-dream-work/dream-trial/src/mcp/verbs.dream,33741,a0dd8f2824adf3d1daa290951be49c77c338a0af84a58b14d4760d4cf51449b0
vouy-dream-work.zip,vouy-dream-work/dream-trial/src/mcp/call_client.dream,vouy-dream-work/dream-trial/src/mcp/call_client.dream,9930,fecdda036973ccdda7626293a09c13e5123937d0bb71cc8b6756b0d26e217518
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches-app/memory.patch,vouy-dream-work/dream-trial/dream-patches-app/memory.patch,5800,fc779b119f73615b178b371b4f298ece21ddadd96f3af12e234cb31e455695f9
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches-app/data-folder.patch,vouy-dream-work/dream-trial/dream-patches-app/data-folder.patch,12733,834d00e2e2c39ef955a2421b788d8ecb668a3ad9ab56c4ef8b84ff531f189b41
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/system_prompt_app.md,vouy-dream-work/dream-trial/assets/system_prompt_app.md,805,1c8c1b3c1e52d4af16e79d19a4e8fa70a44fd88799823dbef1b2f84955a11b84
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/system_prompt.md,vouy-dream-work/dream-trial/assets/system_prompt.md,7131,a36d3319bdedd29b4f95813ee10304fce6e6c74910e8f6c9165d9b953a4d1c7f
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/callback_page.html,vouy-dream-work/dream-trial/assets/callback_page.html,1392,1144b2c38f2baacfe69458b5089705f5c11c6cb9c48e304ef9261d14f8e979e4
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/callback_logo.txt,vouy-dream-work/dream-trial/assets/callback_logo.txt,219,e2a6cabb073d4d29407ae619b9da2ff7d0878e637c654009c894ec0b95c65bf4
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/completion/zsh.txt,vouy-dream-work/dream-trial/assets/completion/zsh.txt,30385,2eb47d7934a52361da1c347975ec52f79d921a326ca7736f6c33243a3934dc37
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/completion/fish.txt,vouy-dream-work/dream-trial/assets/completion/fish.txt,33842,3ff1f647839b0ef88e4c5c72c11d56530975ac937b3859b38c89543f1931952a
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/completion/bash.txt,vouy-dream-work/dream-trial/assets/completion/bash.txt,10374,a24e450450a9e2e58b3076bb8a0f2a2f632ea83bf7b9a0525d20a07b7466a973
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/theme_schema.json,vouy-dream-work/dream-trial/assets/theme_schema.json,11415,508c799fa70a9b5ea183bdcddf74f12728595c311634eba5ef52a5f0a0d54774
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/login.txt,vouy-dream-work/dream-trial/assets/help/login.txt,452,3c5cf4f5b1e6e79ed9a9b1cf90a5d52e8eabbf436853b3719ad25a06e53acc80
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/session.txt,vouy-dream-work/dream-trial/assets/help/session.txt,1331,691912d65bc6e90257bd7fe7690378861447cc87d10bce91c636532109348183
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/ask.txt,vouy-dream-work/dream-trial/assets/help/ask.txt,4946,cd947656e58500abdec3a1ed7ec5fe14967cb02464679b7b4a957d9d228994db
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/sessions.txt,vouy-dream-work/dream-trial/assets/help/sessions.txt,867,c6bfe01ad8a2c627aa10e12596afd9307147f5e796fc0ca23c216268c5adb18f
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/models.txt,vouy-dream-work/dream-trial/assets/help/models.txt,183,2841358e680e191f7735547fa0c36396e1cafcc1ca8b74cad308ce6683631619
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/completion.txt,vouy-dream-work/dream-trial/assets/help/completion.txt,477,603de2b4dfcf740ff3a3a95a400d5f65dbaa7314a891538312c88053cb40b7a8
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/config.txt,vouy-dream-work/dream-trial/assets/help/config.txt,1552,bb4e77ef4c62753ec2acd75278807380b981ed3ef3344135778a1c9f5294b231
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/permissions.txt,vouy-dream-work/dream-trial/assets/help/permissions.txt,485,8020f69c74e912144abf59ac8bc7f9483dd596cb369924d16146ee1035559730
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/pr.txt,vouy-dream-work/dream-trial/assets/help/pr.txt,2005,ffc64abf66d91010b718f5b47a6e980781f292484dad5c1b37df7372ab13bc10
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/status.txt,vouy-dream-work/dream-trial/assets/help/status.txt,150,ac2526100be5bd55b64bc4f86cbfa59a2b880c16293a4e9f47f07dc2df85390b
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/usage.txt,vouy-dream-work/dream-trial/assets/help/usage.txt,577,9a9743e26f42aacdc61a95f3f8bb9b006fe83a3393e9936385cb160781a585a2
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/upgrade.txt,vouy-dream-work/dream-trial/assets/help/upgrade.txt,261,587036492106088fa30aea7fbfb16fb011066108bd8449b0fe6d302ce7819966
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/hook.txt,vouy-dream-work/dream-trial/assets/help/hook.txt,1126,b42e025ceb0b1cae483442534ec4b41f993754889118c3e31957e6ed6fd1f668
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/issue.txt,vouy-dream-work/dream-trial/assets/help/issue.txt,1919,e17fc47e26b10354b20a49e6d0ad5344c0540fb3a8fd2cae9c3c350a32f5cb24
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/main.txt,vouy-dream-work/dream-trial/assets/help/main.txt,7743,4241b29abb3c770dcad5b1ef790e62e8720a816aa14477940401cafc4e274bb7
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/provider.txt,vouy-dream-work/dream-trial/assets/help/provider.txt,85,64c0325398aa9e96a9f96b471b5e0ecc05baf7db6804c004f3a0f6f8dcd02e65
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/logout.txt,vouy-dream-work/dream-trial/assets/help/logout.txt,573,9a78b995ce78f1d5be0fc561e69ef9e77912c13aa9da33da8f7b9899b131385b
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/theme.txt,vouy-dream-work/dream-trial/assets/help/theme.txt,1555,969b5aa727a9e1a0ff3a60a24b7222936c72ed4cd4b28b41d578c3facde41657
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/acp.txt,vouy-dream-work/dream-trial/assets/help/acp.txt,1359,975f9241d28b28e710d3470d0dccc3ac442b7b600f18fb5eb9964e8e4b471e77
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/doctor.txt,vouy-dream-work/dream-trial/assets/help/doctor.txt,981,f958633c4aa32530e12b4b0a4b654514d903a2df8549d89fbe9f3192468e97ae
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/workspace.txt,vouy-dream-work/dream-trial/assets/help/workspace.txt,488,03d7433d67226fbcad41f06341cdf6fcb86b2e924d6f6cd5c1b83d2904275464
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/credits.txt,vouy-dream-work/dream-trial/assets/help/credits.txt,144,410b30360a69c3fba868c1c731a1fe6552e86596c9c616534ce6283081739a48
vouy-dream-work.zip,vouy-dream-work/dream-trial/assets/help/mcp.txt,vouy-dream-work/dream-trial/assets/help/mcp.txt,789,b04ea2f5f998a6062e96566284a9b3cabd83be88f48ea321fad39def5db910f6
vouy-dream-work.zip,vouy-dream-work/dream-trial/README.md,vouy-dream-work/dream-trial/README.md,4907,184ad2e08f24e5bda8a6d935f64a0f18ed560c358acbbda9feadf804527763da
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0002-std-reading-a-line-of-the-input-holds-up-no-other-ta.patch,vouy-dream-work/dream-trial/dream-patches/series/0002-std-reading-a-line-of-the-input-holds-up-no-other-ta.patch,8373,6954da8f7e6dbb8aea03b9b12b4c55615025fdb524e02e1acbf4d668b7cf6025
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0010-sema-a-clause-goes-to-the-function-and-not-to-the-ty.patch,vouy-dream-work/dream-trial/dream-patches/series/0010-sema-a-clause-goes-to-the-function-and-not-to-the-ty.patch,4220,54b2e8788368d6b440ba76a46c1cf182ad9f7b7aea4d87d46df9891771fdb323
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0007-std-the-place-of-a-list-in-a-Document-needs-no-assum.patch,vouy-dream-work/dream-trial/dream-patches/series/0007-std-the-place-of-a-list-in-a-Document-needs-no-assum.patch,1072,17badcc9526631617f810b945b167ce1780256492f3bcd792647a469f9c1430e
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0009-std-SHA-256-by-instructions-is-not-held-up-by-the-up.patch,vouy-dream-work/dream-trial/dream-patches/series/0009-std-SHA-256-by-instructions-is-not-held-up-by-the-up.patch,2319,3fd2c821390adeedb99a5a8e92e34f1ab4ab415e2a35a91eeefb86c3ab4e9f73
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0005-http-a-client-asks-through-proxies-follows-redirects.patch,vouy-dream-work/dream-trial/dream-patches/series/0005-http-a-client-asks-through-proxies-follows-redirects.patch,42885,4d9fcb5841599380168671e5b4bc25b7540b4f27b2929c3530533e42079a81a5
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0015-codegen-the-upper-halves-are-cleared-before-SHA-256-.patch,vouy-dream-work/dream-trial/dream-patches/series/0015-codegen-the-upper-halves-are-cleared-before-SHA-256-.patch,6878,5fcf564239f7305bf4a81508da76f19f6044170aba29a46b52af9ae3891c2818
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0006-std-writing-to-a-command-that-has-ended-is-an-error-.patch,vouy-dream-work/dream-trial/dream-patches/series/0006-std-writing-to-a-command-that-has-ended-is-an-error-.patch,2542,271a323aa8c0dfaea6b13be801b9f5fb39b446ebc23ebac9e3f5f14af526e553
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0013-lower-a-constant-of-text-is-a-pattern.patch,vouy-dream-work/dream-trial/dream-patches/series/0013-lower-a-constant-of-text-is-a-pattern.patch,4189,ff919c1b9221a1a5842fb80f0ecc51bd1b4728534e1ce5511337c2d12d290749
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0019-borrow-what-a-move-closure-takes-only-sometimes-is-g.patch,vouy-dream-work/dream-trial/dream-patches/series/0019-borrow-what-a-move-closure-takes-only-sometimes-is-g.patch,5555,bfe54b3450811010568f31603c8df92cadbab5e7cc02fee04756912b0e18b440
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0001-std-a-split-by-a-letter-may-move-after-it-has-starte.patch,vouy-dream-work/dream-trial/dream-patches/series/0001-std-a-split-by-a-letter-may-move-after-it-has-starte.patch,1227,23aa7be049e244bf67a16a2a0b9735a530a199adc98c819ad8ec330a9cb0691d
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0004-std-a-Document-owns-a-JSON-value-and-gives-its-memor.patch,vouy-dream-work/dream-trial/dream-patches/series/0004-std-a-Document-owns-a-JSON-value-and-gives-its-memor.patch,9003,5f7d95e3fa48c0d069352898b0c21a367763a454be8bd194c7c6b27fc1a0aa9a
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0014-borrow-an-iterator-of-a-service-lends-what-it-lists-.patch,vouy-dream-work/dream-trial/dream-patches/series/0014-borrow-an-iterator-of-a-service-lends-what-it-lists-.patch,16300,5758670d8b8d16ff10526122359bbe92089c90504b573f2cc9cd004ba8a10da0
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0008-std-the-ledger-names-what-waiting-for-input-and-look.patch,vouy-dream-work/dream-trial/dream-patches/series/0008-std-the-ledger-names-what-waiting-for-input-and-look.patch,3456,919e7b4e51c84098e95c16f0670e1ffd00fec4cb74f77497e46ec6136066aee1
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0016-sema-a-field-that-is-moved-by-its-name-is-written-ou.patch,vouy-dream-work/dream-trial/dream-patches/series/0016-sema-a-field-that-is-moved-by-its-name-is-written-ou.patch,3990,a9f99ffb5766c33ae98e1177e8de17644acfdd19c85efde0646ec7cc845dcd6f
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0017-sema-a-call-after-an-else-is-put-behind-parentheses.patch,vouy-dream-work/dream-trial/dream-patches/series/0017-sema-a-call-after-an-else-is-put-behind-parentheses.patch,5098,87e8044474d2aa93df3f90aa36b8141157e2a70dff141d68131471f750ee4843
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0003-std-a-time-limit-ends-the-whole-group-of-a-command-a.patch,vouy-dream-work/dream-trial/dream-patches/series/0003-std-a-time-limit-ends-the-whole-group-of-a-command-a.patch,12912,13a15deb4a9af40ce5a5bcaa9633ba8083a5fabdb4471f268df555cea76d0d7c
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0018-sema-a-name-with-its-whole-path-gets-a-use.patch,vouy-dream-work/dream-trial/dream-patches/series/0018-sema-a-name-with-its-whole-path-gets-a-use.patch,3709,285a4216b68b90d6852836312a00e527461959211a4fde08a313ddd32a1ba098
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0012-borrow-what-an-inner-arena-did-not-make-is-given-bac.patch,vouy-dream-work/dream-trial/dream-patches/series/0012-borrow-what-an-inner-arena-did-not-make-is-given-bac.patch,6519,c25236dd09eff27e53bad0db5f7c53fd1cba99cf49145d180c78f86ecc0d8de4
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/series/0011-std-a-field-and-a-variant-say-their-name-in-JSON-wit.patch,vouy-dream-work/dream-trial/dream-patches/series/0011-std-a-field-and-a-variant-say-their-name-in-JSON-wit.patch,11997,34574955dd21cedfb9032c46fc1be90ce566bbd2a63769904c401aa7bf18a8eb
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/LICENSE-dream.txt,vouy-dream-work/dream-trial/dream-patches/LICENSE-dream.txt,1061,e776600f641baae3fd37387829b40fe2d7c12d01785dc8b846658b7cbb0342e3
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream-patches/README.md,vouy-dream-work/dream-trial/dream-patches/README.md,238,a2bfeaf4b037c573a2d9bb43de5e7013f5849b7ccd0e35b3d209c82d301ad492
vouy-dream-work.zip,vouy-dream-work/dream-trial/KNOWN_DIFFERENCES.md,vouy-dream-work/dream-trial/KNOWN_DIFFERENCES.md,11029,7e3f0935c090a87c2f47a097dc10623a67de847c569ce2cd3a291bc4da97d895
vouy-dream-work.zip,vouy-dream-work/dream-trial/.gitignore,vouy-dream-work/dream-trial/.gitignore,32,d182f2a20ced9b3117d72521a2c4b21e9be9d70e97be9e9152ebce612ec3e3c0
vouy-dream-work.zip,vouy-dream-work/dream-trial/launcher/check.py,vouy-dream-work/dream-trial/launcher/check.py,3390,9a277f0fe5ba9da93b8a7b7c0aed1cc939ad0fc40ffe774f70915a0f137ebd21
vouy-dream-work.zip,vouy-dream-work/dream-trial/launcher/main.dream,vouy-dream-work/dream-trial/launcher/main.dream,3619,61d6d7001dc35cf515d369fa45520987b6c1dd52ced6734c0a62ec3b569320d9
vouy-dream-work.zip,vouy-dream-work/dream-trial/launcher/try.sh,vouy-dream-work/dream-trial/launcher/try.sh,741,7db304cae3b3bee12f3e673de6e0757098758a70b91abc97eb697eb9cbdb0cc1
vouy-dream-work.zip,vouy-dream-work/dream-trial/launcher/place.dream,vouy-dream-work/dream-trial/launcher/place.dream,1872,fe9a7113611cee693fa9bf03641642eed2f8b9deb7d5b4cc2434f0200584226a
vouy-dream-work.zip,vouy-dream-work/dream-trial/launcher/dream.assume,vouy-dream-work/dream-trial/launcher/dream.assume,168,3781d62e8ee00183ba7f53e8e307b4bdaf7beb4a0f0841e87474b07e1802ae9f
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream.toml,vouy-dream-work/dream-trial/dream.toml,111,5cbaf49fd9f701a3a658bf31e1a54f03ac0210f88e73d28cddaa00edd03a21f1
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/macos.sh,vouy-dream-work/dream-trial/package/macos.sh,2891,3103dee757486de8f376867b2b56ed2a1a1192f7e49d3a2f090045ff65a36025
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/setup.sh,vouy-dream-work/dream-trial/package/setup.sh,138,c2e6b77fe0334226c0e875f87efbebbf99fc1c3c20349f345b5f0c27a14a8326
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/README.md,vouy-dream-work/dream-trial/package/README.md,5456,f5d7bef84c5b602a0a004ffbf5e62e35c32676bb00c863bc1c6816db428faadd
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/licenses/dream-MIT.txt,vouy-dream-work/dream-trial/package/licenses/dream-MIT.txt,1061,e776600f641baae3fd37387829b40fe2d7c12d01785dc8b846658b7cbb0342e3
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/engine-README.md,vouy-dream-work/dream-trial/package/engine-README.md,1205,b2033e47c6cce771a85fb315ece1a57e921d95dfbfd64d6816ca0673f1c79849
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows.sh,vouy-dream-work/dream-trial/package/windows.sh,5783,b642915f5433c2d422bb3ece4ef7a523f6237250991aaa27c7cba96445f42eaf
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/linux.sh,vouy-dream-work/dream-trial/package/linux.sh,3779,5cd3b13ed5ce18bd92984238fb400c4a528a10ceb4d8203cf6e6a199385bf8fd
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/starter/starter.manifest,vouy-dream-work/dream-trial/package/windows/starter/starter.manifest,1327,a8d5c88466e5035ce775295b648c44ec1010ba9d246ce46a4c492b767b4e4b16
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/starter/starter.rc,vouy-dream-work/dream-trial/package/windows/starter/starter.rc,847,6eeb532b99134e96790999abc31d788867e09e7808bf93fe2b24f35dd9c53e4b
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/starter/starter.c,vouy-dream-work/dream-trial/package/windows/starter/starter.c,16743,dfc3fa3ee5125610f2be63a8443a969b73f2bcbad1a8bcce7e1234741be9d70f
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/starter.sh,vouy-dream-work/dream-trial/package/windows/starter.sh,1157,132c926ab6bff342ed88ea525308457eae2703d3f0d6968127706498de1144a9
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/README.txt,vouy-dream-work/dream-trial/package/windows/README.txt,6037,2752bae6128897c27b11e5ed04e934edd6363a0d62ae44c0717b3aa918451bcd
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/vouy-dream.cmd,vouy-dream-work/dream-trial/package/windows/vouy-dream.cmd,394,3ea160f7edc93b3175102b179210b531587c288e67d87add862ed106f7448d36
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/Start Vouy Dream.cmd,vouy-dream-work/dream-trial/package/windows/Start Vouy Dream.cmd,2440,8866e9f55cb8aea2132b1a3d96564e39169751bd02281b083cd260d08d148948
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/make_app.py,vouy-dream-work/dream-trial/package/windows/make_app.py,4038,a32aa9df23c6446f9de896885aa75b7c87347ff8a9ecb6b8de94b9146b202e25
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/setup.nsi,vouy-dream-work/dream-trial/package/windows/setup.nsi,12273,c4f2fdefce454f550aed18cbefb5348ff1076e997afd6df0e313191b0030acd1
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/setup.bmp,vouy-dream-work/dream-trial/package/windows/setup.bmp,117886,2d0c0f5da1371a901660dd1c6c08c19ff7b519781dc1980cbcab7a9f997df0f5
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/windows/ENGINE-README.txt,vouy-dream-work/dream-trial/package/windows/ENGINE-README.txt,2816,428eb8aa55cb360f23607fd1e21db22894bd7bcd06381265e2233f11e90e188b
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/build_all.sh,vouy-dream-work/dream-trial/package/build_all.sh,2847,f4da7ca8529c167009a55058f2069ee76a44ea0172025b5bcb2ed09f568effb9
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/macos/README.md,vouy-dream-work/dream-trial/package/macos/README.md,4196,90816d9866b2a88184f3a2d10fd334e03491aa9f3db2f061142035e6ff5b192b
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/macos/engine-README.md,vouy-dream-work/dream-trial/package/macos/engine-README.md,1623,84ebe1c35526937ba7961b035135fbe7f4a983618a29aa35ed19a8ca246221b9
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/macos/check_program.py,vouy-dream-work/dream-trial/package/macos/check_program.py,3774,33b4810d44f25d6fad3847e40bfcad9f7936a4d72cc2f47f3810021b6f471e4e
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/macos/Start Vouy Dream.command,vouy-dream-work/dream-trial/package/macos/Start Vouy Dream.command,3253,3d738214b64ebbc3bf22d54afbe29fc2ed06d094473f34d0966780c5ddcb69fe
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/notices.sh,vouy-dream-work/dream-trial/package/notices.sh,2055,b70a1cda8c0f3451a0850d929cf1755b3a2d808ba7f279e95f9dc27cb737b8f2
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/appimage/AppRun,vouy-dream-work/dream-trial/package/appimage/AppRun,2536,3fe033c04a98bfc860b4630956981606c8563cf925b8a01e13a5fda23b3c83a8
vouy-dream-work.zip,vouy-dream-work/dream-trial/package/appimage/again.sh,vouy-dream-work/dream-trial/package/appimage/again.sh,224,eecdce120572d707022d3dd7f3c43235e68a3f8fc0b6539e1468f10c7ac3b575
vouy-dream-work.zip,vouy-dream-work/dream-trial/build.sh,vouy-dream-work/dream-trial/build.sh,356,891b8629214704ebb33349ac053abbf92c391842f89928f684f42aae8e206915
vouy-dream-work.zip,vouy-dream-work/dream-trial/ARCHITECTURE.md,vouy-dream-work/dream-trial/ARCHITECTURE.md,3558,90c0f8781d029401c5c48bd4adc6fd547caf1534f0e553b27ed2df2c74db982a
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/shell.md,vouy-dream-work/dream-trial/contracts/shell.md,3297,40b2852717862f97c34d6fe0866b564979ba6481670dbd89e5d93ea1fc679140
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/codecs.md,vouy-dream-work/dream-trial/contracts/codecs.md,6697,0488294bd484895cfa612b74b3f25fc5bee9405cdcc474de26551b253ed3ce75
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/search.md,vouy-dream-work/dream-trial/contracts/search.md,1986,42aa098a9c749fa8428b9a0e68314917be6b78c3c3b90c043f44550109bfe737
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/context.md,vouy-dream-work/dream-trial/contracts/context.md,8762,275af362ecec92117517bba702e1846519d0c79817d1e1c6994cffb2d55887be
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/mcp.md,vouy-dream-work/dream-trial/contracts/mcp.md,6641,26bc5841584f29340f457339b3bd3421ed71ac334cdd15983864eb955c1f1fd4
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/FAILURES.md,vouy-dream-work/dream-trial/contracts/FAILURES.md,45838,ca4b810a1678ce0a55a5fa68f5610a916b3176a4b6d50bb796c82440776f1995
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/skills.md,vouy-dream-work/dream-trial/contracts/skills.md,5572,307819f5582f0cf6c0b492d4e839c866576286a317bf52f49b7a5cceb44d91e2
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/package.md,vouy-dream-work/dream-trial/contracts/package.md,1631,6ca27089d2d5ec8d66d85d746cd8327e4f07976b2def05f1a6561fb709f37ce3
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/files.md,vouy-dream-work/dream-trial/contracts/files.md,3465,1be17621f713bb421a2ae50ce97b893258947dfea246edced8a135239defd41c
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/cli.md,vouy-dream-work/dream-trial/contracts/cli.md,7393,95c26fe3f94ff28290b8797ea8a6bc42ee370e7fcf4c93a8cac21fd65db36777
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/CORE.md,vouy-dream-work/dream-trial/contracts/CORE.md,3011,5b82f012b34a7773079565af28e221f0511c2c47916c07c2f5078e61a31f874f
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/conformance.md,vouy-dream-work/dream-trial/contracts/conformance.md,4074,af5a6798ec2de0fec1bad2c8e995456260e36da8cc43c26260aece217d1c0642
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/CHANGES.md,vouy-dream-work/dream-trial/contracts/CHANGES.md,12468,ac77d120104cca85fb2923b247c1acca6e56ae26e33f945ca9ec34ed9f42906e
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/providers.md,vouy-dream-work/dream-trial/contracts/providers.md,3800,6d8b2df7a531c1e85f6a9a25d085db7779fd60c60d4300b4d13ccb2342f7774e
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/transport.md,vouy-dream-work/dream-trial/contracts/transport.md,7493,52dab5ecd429e75ac3bbf9aba2cb90d94b3be8f50bdb841f6b7810305787c27a
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/web.md,vouy-dream-work/dream-trial/contracts/web.md,6231,f9877552494ae8cc5a00e1b8dd96b2450885da4e7c97ea9a042e18623c16d531
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/permissions.md,vouy-dream-work/dream-trial/contracts/permissions.md,8298,eeacba92994046c686ba38cb5f9e7c21670efe37415c8d4cc8a31e4071ec813d
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/config.md,vouy-dream-work/dream-trial/contracts/config.md,6102,076325a7c3541296a2fb52c1090543557e732a0eccb73ab4068bd08a991acbdd
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/session.md,vouy-dream-work/dream-trial/contracts/session.md,21278,a9b6402748f8e18fa213a31ccebae084ac4ad7a3046cd64f3dc7e8c6f1709b00
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/conform-tools.md,vouy-dream-work/dream-trial/contracts/conform-tools.md,2549,6c056ed32957a61966d898686b3105f7a321193f13e16440d9349978d31a1d0b
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/REQUESTS.md,vouy-dream-work/dream-trial/contracts/REQUESTS.md,19653,e81f2c8eec771dfe03e94e321f39d8ed8f39b6f4d72715192601dd0d4071bd3a
vouy-dream-work.zip,vouy-dream-work/dream-trial/contracts/agents.md,vouy-dream-work/dream-trial/contracts/agents.md,13102,077e0d6f3d02c5f7257458fe4a54305bc0e6e51fb4b37ecc4df33ffc1607fd1a
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/report.py,vouy-dream-work/dream-trial/conformance/report.py,3028,544c3c490fad21da81676b01e3158bd467cfcc9aa24cffcce85340df82c838e5
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/attack_git_config_exec.py,vouy-dream-work/dream-trial/conformance/attack_git_config_exec.py,2255,1d8fad11cee528df99ec2da116889fbed3059aafb93d51c05359c85b49567fdf
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/prove.py,vouy-dream-work/dream-trial/conformance/prove.py,4087,250d19075dd99528f3cf084a3983c7f667f885da8a8bd18a8426fd1ad60e0fba
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/cli.py,vouy-dream-work/dream-trial/conformance/scenarios/cli.py,39210,5901f6bbc1397458b7c1d5c607f01c3e74bc4e3285a8b2a624af1cf9b4813602
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/tools_calls.py,vouy-dream-work/dream-trial/conformance/scenarios/tools_calls.py,12132,51d0914a3809bd2a419b756594f2b8ef8980b3040427951b01b140432e2e380f
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/tools_other.py,vouy-dream-work/dream-trial/conformance/scenarios/tools_other.py,12780,c75155eba61f376060f2fac184ba89524235ed65eacfbe340785e7e3c71f9e83
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/stability.py,vouy-dream-work/dream-trial/conformance/scenarios/stability.py,3259,7deb00145dbf3a259b21352bbfdb633b1307aa89d9186360f4bc9800da32cdc2
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_routes.py,vouy-dream-work/dream-trial/conformance/scenarios/_routes.py,13225,adbf9bb50bb505801e08972bd00ad4f3ebfe62e307520e7a7308486a6e809438
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/tools_search.py,vouy-dream-work/dream-trial/conformance/scenarios/tools_search.py,6549,dc6927bb4612ee0008d30ad7bab2e626a42986e1e0fdb24e75ea83a8c535b44e
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/tools_shell.py,vouy-dream-work/dream-trial/conformance/scenarios/tools_shell.py,13367,7fa66607d9061c5c8d328d587336b6e0937a95fe5235a488d8e7163901110416
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/provider.py,vouy-dream-work/dream-trial/conformance/scenarios/provider.py,23455,10df52c5966a2f16cee7d6f18b773b415c2215b45edbb47a2385fca81dc78cb6
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/mcp.py,vouy-dream-work/dream-trial/conformance/scenarios/mcp.py,21588,418c400c0e4935508780fe07fdf82a68d967abef25d882f0f2dae1d739ba6ef8
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/mcp_questions.py,vouy-dream-work/dream-trial/conformance/scenarios/mcp_questions.py,7631,e6eac175a2f8164f2e87c3d6d73050d5461858bf404d7deb989ce8245c8ee3a0
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/attack_context.py,vouy-dream-work/dream-trial/conformance/scenarios/attack_context.py,4955,69739010e5c5f8f9962edc11c1adfb7ca8c864db10cdbb12f55723093dc8b073
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/provider_edges.py,vouy-dream-work/dream-trial/conformance/scenarios/provider_edges.py,8177,abdf7e49a454a9e8029f67e30b567c5e9de5c168f82a74b22f9c14f82c84c208
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/zz_guard.py,vouy-dream-work/dream-trial/conformance/scenarios/zz_guard.py,6849,2914c95ec8733070290840748a777cb306c3519be702047529cbcee818fc257b
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/core.py,vouy-dream-work/dream-trial/conformance/scenarios/core.py,23256,b184f478a2cf709c1463052b8b7543c110efdc645a7fbacd896bd33e885284ee
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/commands.py,vouy-dream-work/dream-trial/conformance/scenarios/commands.py,13914,4b6caf07f03e5874372c29fd22e79bd70b62ad56d7ce61bd7557d0bcf86cf070
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/attack_parity.py,vouy-dream-work/dream-trial/conformance/scenarios/attack_parity.py,8756,0b28211922cd4ea1a9b7249b4eb45ddad4e8b4a43171810deab7e2154c4a79f9
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/mcp_life.py,vouy-dream-work/dream-trial/conformance/scenarios/mcp_life.py,5030,9494a4bda50a1674f5f3c3dd13f2525f20f8764819ff23a7240a4b817ba50487
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/stopping.py,vouy-dream-work/dream-trial/conformance/scenarios/stopping.py,4337,307086e22b3ddb76002ba15b1f65abce67b961bfff422cdfa2f565a5521d3658
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/attack_compat.py,vouy-dream-work/dream-trial/conformance/scenarios/attack_compat.py,5798,5178b28cf1043f0590cdc41da879459fe6da89e38f27b6132edbaa95fa1af597
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_report.py,vouy-dream-work/dream-trial/conformance/scenarios/_report.py,3510,7c2d376747a0b5a37d27b7c0e7f1101d8c15c78feabdd1ba91d0adf37adaf050
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_mcp_asker.py,vouy-dream-work/dream-trial/conformance/scenarios/_mcp_asker.py,3905,9ee5024eed337ff118f140211bd12c020227beb8d0449a7910e9ccbb10135d6c
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/mcp_call.py,vouy-dream-work/dream-trial/conformance/scenarios/mcp_call.py,19109,b3233eb5924116037a440756d503e0c7e79e25aaeabe2ddd129365a067a2377e
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_copilot.py,vouy-dream-work/dream-trial/conformance/scenarios/_copilot.py,4163,f7353f0e4027a3962882c5f1796ca7da130dfc76078635d8237495a9474f6919
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_mcp_server.py,vouy-dream-work/dream-trial/conformance/scenarios/_mcp_server.py,6105,177713471d86b8c06556a8cdda5915c483a50b839540e0acfb47c30687fbcf38
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/routes.py,vouy-dream-work/dream-trial/conformance/scenarios/routes.py,21707,af2bef42ff510c4dc329418d8c1d42590568e35077d382830acfda68aae70f09
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/attack_cards.py,vouy-dream-work/dream-trial/conformance/scenarios/attack_cards.py,8473,8ecbe7121e908da634ed0341e44951d6cd5dbcb0d22beb5189da9cf386690e83
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/grok.py,vouy-dream-work/dream-trial/conformance/scenarios/grok.py,14802,c3b56c9841bdacf6dfd5f490bcb8d8b68d9b02586bc4dfce9365219f656b4d16
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/reload_edges.py,vouy-dream-work/dream-trial/conformance/scenarios/reload_edges.py,8400,e2c2f8e32b7cb9421f3ffe6d45e3fdd8152c5b0f3952407be15af29b32e89343
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/subagents.py,vouy-dream-work/dream-trial/conformance/scenarios/subagents.py,14226,a46ab6e004c8a123e9240c6435e147c92e6052667fad8fb8a46bd0b5a38a13f6
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/compaction.py,vouy-dream-work/dream-trial/conformance/scenarios/compaction.py,10309,23d74e0fb09ee47c8bb0c516549d9f17278da07845d4dfecc1a36e73e6435f30
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/attack_data.py,vouy-dream-work/dream-trial/conformance/scenarios/attack_data.py,6814,ab1f224514d98ecb0111426eaa9703d0164d2a71fb124b008b332e801339ea79
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/tools_code.py,vouy-dream-work/dream-trial/conformance/scenarios/tools_code.py,26479,f0af5116fa62d2f7ef0a20780ec8f1ef44e7aaa6961ca143f238bb48cbafc6f8
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/app_asks.py,vouy-dream-work/dream-trial/conformance/scenarios/app_asks.py,2025,4fbeaa62b6d3031f61ae21ae93b92f8436169fcc01231c177076c8cd123ef4ba
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/mcp_login.py,vouy-dream-work/dream-trial/conformance/scenarios/mcp_login.py,5362,815dd87a624e0193054d4c5d56185335254f580b2ccfc0d3e694d7939737ee6d
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/attack_saving.py,vouy-dream-work/dream-trial/conformance/scenarios/attack_saving.py,4921,86b65e47a191c007aa40fdd141518d125e5cfa79aae0f213f8b02ae7bb035362
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/permissions.py,vouy-dream-work/dream-trial/conformance/scenarios/permissions.py,37205,a2eb7006d3f99ac72154a12cfb32fb4d99eae8036ddcd469dae1e43c60c3c223
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_offered_tools.json,vouy-dream-work/dream-trial/conformance/scenarios/_offered_tools.json,15887,eb6febbc01fd47426c05cd76aa3dd346b2edcad5ce5e74abb558e2c2afb7139e
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_bench.py,vouy-dream-work/dream-trial/conformance/scenarios/_bench.py,5983,c55c1b5f844ba50c192af54afa816b2d5850a8dc382e9bb19fb9bed0f1c01ad2
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/vision.py,vouy-dream-work/dream-trial/conformance/scenarios/vision.py,7735,6ed69b4fbab1324a28d35d5e6d9e3f6284a3246bf7b593ca69c57a77ea48250e
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/hooks.py,vouy-dream-work/dream-trial/conformance/scenarios/hooks.py,16789,3f12cd5334d09c8330ff7c5c1d8eb546bc7f5afd5371438113c2a8cb6f706bd3
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/session.py,vouy-dream-work/dream-trial/conformance/scenarios/session.py,41964,9d361e256b0d080c7142f572c508d87cb408ce8c5bd3320b8d29354c7bb38b76
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/_mcp_login.py,vouy-dream-work/dream-trial/conformance/scenarios/_mcp_login.py,5146,3e90be11ce779608cfc68ca32db3a32a844c9b5426f40e68d64f6026ae0bab59
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/zz_attack_security.py,vouy-dream-work/dream-trial/conformance/scenarios/zz_attack_security.py,11396,3fa2a8c3da53b1247d10ae2a91a40e9f9f03f9d7d75c39ebf2cbbe4c3a08c713
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/app.py,vouy-dream-work/dream-trial/conformance/scenarios/app.py,4280,d02598f76de7e46b17c6254c7b5ff5107cb1545f4761145689ecad0b3c6848e1
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/skills.py,vouy-dream-work/dream-trial/conformance/scenarios/skills.py,9746,ec2bc1a92eaea6d01db848e5fb83d1f8fcc2d994e0e2da0b5dabe0ec062b9030
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/tools_files.py,vouy-dream-work/dream-trial/conformance/scenarios/tools_files.py,14223,2224d603526145e1e67a57f184a654d291322bfdc71835a83d49e8815c66b171
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/scenarios/leftovers.py,vouy-dream-work/dream-trial/conformance/scenarios/leftovers.py,7613,a3c430f5ae65c78b6ea9582845433b813b8c60174c600343649a28f832e7df60
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/mutant.py,vouy-dream-work/dream-trial/conformance/mutant.py,6523,583667927f4fff4fb109af32d8e05286e781956f629ff4a2717220a591008fbd
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/run.py,vouy-dream-work/dream-trial/conformance/run.py,7032,5bb9d4e7161f335a777c6d80aae465f5ae2641106ed215a8f3d81b73f2f37c78
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/strict.def,vouy-dream-work/dream-trial/conformance/windows/strict.def,634,e33c917b1a3e08bab24a519204e79170d61cd3b9049ff931ac34c47c1eb12dcc
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/strict.c,vouy-dream-work/dream-trial/conformance/windows/strict.c,7864,2237a41dea4a10e5c4978305cac11deb296b334ceafa1772b10fcdb129795214
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/newer.c,vouy-dream-work/dream-trial/conformance/windows/newer.c,2430,a919c5357074804f71e7c277acc8e016f7b17486ebe9bb2cafdc7e4e14fe09e6
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/README.md,vouy-dream-work/dream-trial/conformance/windows/README.md,1850,59e54696ababde58c6aaae387c14c6a6a97a46e83d4808a1170cf710a17a5345
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/unix.c,vouy-dream-work/dream-trial/conformance/windows/unix.c,3493,b37f4f266e5416ae7d8d4500c13b4b286a4640943a46e6ea695e0ffe6741ce04
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/engine.py,vouy-dream-work/dream-trial/conformance/windows/engine.py,9325,9ee537c297ff58dc23c0f9870579332779a6c6ff1d32165a1a18fac725561d75
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/start.c,vouy-dream-work/dream-trial/conformance/windows/start.c,692,6ddbaa08ade9bbeb80ca1cb3bb44e604170eae8b46248d4b7e25990b9031bccb
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/windows/build.sh,vouy-dream-work/dream-trial/conformance/windows/build.sh,1262,707de1d43420c35f0ef451686731439ad761867028c1ae0afee5440deba7fea8
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/check.py,vouy-dream-work/dream-trial/conformance/lib/check.py,1241,266057aaba60f183ab6685b8c480ce1e9ae52107633d97e65e06fa5957125210
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/world.py,vouy-dream-work/dream-trial/conformance/lib/world.py,5669,ff38835e1fb400e04940fa93f7b5ffc3b226a90474bf7fe050af51f538a21be2
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/windows.py,vouy-dream-work/dream-trial/conformance/lib/windows.py,2956,28b5b8f10dafe5d6c010bb1dbfb2adfeb8e02e5ccdc30bf9c2d4c8e00988318a
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/provider.py,vouy-dream-work/dream-trial/conformance/lib/provider.py,17921,adc1f6019aa0bbb754ee003b9b084f124a41eaf535f292855fc3ce76b0a961aa
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/__init__.py,vouy-dream-work/dream-trial/conformance/lib/__init__.py,257,5ecbf23318111f6c1cca837e57cb654ca0a68b00d633a768ec18bbc69e89347a
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/engine.py,vouy-dream-work/dream-trial/conformance/lib/engine.py,10614,c4e5f99928c8d5f9aa341b847fa72123c5e91c2925832ddf5546f84b10168345
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/readers.py,vouy-dream-work/dream-trial/conformance/lib/readers.py,4559,c0cfa10d14a6ce36f1996681ef66b08dad989986d406bcc6ef804f4602c353b1
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/lib/registry.py,vouy-dream-work/dream-trial/conformance/lib/registry.py,520,08f1cca492608a24f686bfa64c5e33e6685a64137cea7c0ddce30d0f6d2e499b
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/mcp_servers/http_server.py,vouy-dream-work/dream-trial/conformance/mcp_servers/http_server.py,11120,2d3d96b31f4ef34519b000bd698fb89042c9744c4d1f9ef50816ace4c636f73a
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/mcp_servers/tool_server.py,vouy-dream-work/dream-trial/conformance/mcp_servers/tool_server.py,6903,dbf4d23cce3fceff9d03b345acd42a74b4718eab54cb28d5c5befc09ed25707d
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/mcp_servers/command.dream,vouy-dream-work/dream-trial/conformance/mcp_servers/command.dream,758,bd816960af30b3056199037f367d6ea1f79c4f64fd1d9544e72e246886316f23
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/mcp_servers/drive.dream,vouy-dream-work/dream-trial/conformance/mcp_servers/drive.dream,4804,7dee996493f8a620de40862c1ea4c82208086c47e744a732ab4a0676f99b0ef8
vouy-dream-work.zip,vouy-dream-work/dream-trial/conformance/mcp_servers/stdio_server.py,vouy-dream-work/dream-trial/conformance/mcp_servers/stdio_server.py,1506,8b75c2dcfa8b9eb51ae788ae1d122af9c2a833b5bba73aee801e09bb4ac07a70
vouy-dream-work.zip,vouy-dream-work/dream-trial/dream.lock,vouy-dream-work/dream-trial/dream.lock,179,9495b0c9ebe4ef66c20b8b58d93a50acb78b68e328873ad3a0036ee8df113246
vouy-dream-work.zip,vouy-dream-work/dream-trial/bench/bench.py,vouy-dream-work/dream-trial/bench/bench.py,19323,29b196ce6495bf4b921da49d392204151b20cbc08d484d4922a31cad738ed784
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0002-std-reading-a-line-of-the-input-holds-up-no-other-ta.patch,vouy-dream-work/dream-compiler-fixes/series/0002-std-reading-a-line-of-the-input-holds-up-no-other-ta.patch,8373,61d27f132d1d2a5804a2a12b948f83a78801bb34885bfc1182ea073b7fc6f572
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0010-sema-a-clause-goes-to-the-function-and-not-to-the-ty.patch,vouy-dream-work/dream-compiler-fixes/series/0010-sema-a-clause-goes-to-the-function-and-not-to-the-ty.patch,4220,628be145aaf4bb24ce64443f5c6bd801df0752a3a7f4156c67319172c44467ee
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0007-std-the-place-of-a-list-in-a-Document-needs-no-assum.patch,vouy-dream-work/dream-compiler-fixes/series/0007-std-the-place-of-a-list-in-a-Document-needs-no-assum.patch,1072,c8c962890c914c214112b3c8f96157bc15bca6a55ccb7a4051484aa34818ad13
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0009-std-SHA-256-by-instructions-is-not-held-up-by-the-up.patch,vouy-dream-work/dream-compiler-fixes/series/0009-std-SHA-256-by-instructions-is-not-held-up-by-the-up.patch,2319,339fca742627276be9d2063c8285e79eb75b5b91deee0148acae18b0d6154f3b
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0005-http-a-client-asks-through-proxies-follows-redirects.patch,vouy-dream-work/dream-compiler-fixes/series/0005-http-a-client-asks-through-proxies-follows-redirects.patch,42885,6601aa89237017383a60d1f0a0c4edeb7fcd1b3b30d499277f4a6a30f733a4f1
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0015-codegen-the-upper-halves-are-cleared-before-SHA-256-.patch,vouy-dream-work/dream-compiler-fixes/series/0015-codegen-the-upper-halves-are-cleared-before-SHA-256-.patch,6878,595b646bcbba178a0f7fec40a67940bd3e7bfff808b97686d102a36c61029ba4
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0006-std-writing-to-a-command-that-has-ended-is-an-error-.patch,vouy-dream-work/dream-compiler-fixes/series/0006-std-writing-to-a-command-that-has-ended-is-an-error-.patch,2542,cb645ce536c45fb90f46f5c58074597e42ec9c51b72785460cd22c8de9cf86cc
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0013-lower-a-constant-of-text-is-a-pattern.patch,vouy-dream-work/dream-compiler-fixes/series/0013-lower-a-constant-of-text-is-a-pattern.patch,4189,5bef2ea227601edbcd86a1d9a67c2a4032953b61274e42bacbd3c6042261129b
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0019-borrow-what-a-move-closure-takes-only-sometimes-is-g.patch,vouy-dream-work/dream-compiler-fixes/series/0019-borrow-what-a-move-closure-takes-only-sometimes-is-g.patch,5555,0f04ac4a1e3a69afd6f70e938b42d47d961cd4b787545e48cea29f2e5155512c
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0001-std-a-split-by-a-letter-may-move-after-it-has-starte.patch,vouy-dream-work/dream-compiler-fixes/series/0001-std-a-split-by-a-letter-may-move-after-it-has-starte.patch,1227,912565a3804b6e19e8c976f58bd52df1ef7b8f026efaf6131743ecd44cdca58f
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0004-std-a-Document-owns-a-JSON-value-and-gives-its-memor.patch,vouy-dream-work/dream-compiler-fixes/series/0004-std-a-Document-owns-a-JSON-value-and-gives-its-memor.patch,9003,f489b3e3cda9ea4b34764129cdd89dd54849a98db3337a01650485257e676d9b
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0014-borrow-an-iterator-of-a-service-lends-what-it-lists-.patch,vouy-dream-work/dream-compiler-fixes/series/0014-borrow-an-iterator-of-a-service-lends-what-it-lists-.patch,16300,6b156b111d817ece21cd77c7297433073a6bd5989916dcd6f973d4dc20a43876
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0008-std-the-ledger-names-what-waiting-for-input-and-look.patch,vouy-dream-work/dream-compiler-fixes/series/0008-std-the-ledger-names-what-waiting-for-input-and-look.patch,3456,af3848e634779e7488a5efe7a66d7709eb94a3b690ea1f0d3878689aba3235e4
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0020-std-SHA-256-is-pure-again-the-compiler-clears-the-up.patch,vouy-dream-work/dream-compiler-fixes/series/0020-std-SHA-256-is-pure-again-the-compiler-clears-the-up.patch,2310,c050512549d5b4cd030afdaf58b807d46524d5c7a1531ff01cdb54497f1e831c
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0016-sema-a-field-that-is-moved-by-its-name-is-written-ou.patch,vouy-dream-work/dream-compiler-fixes/series/0016-sema-a-field-that-is-moved-by-its-name-is-written-ou.patch,3990,9acbb8e676bff58846260c674ddf19cf5124176e0c9b6b09cd06516bc52bba7e
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0017-sema-a-call-after-an-else-is-put-behind-parentheses.patch,vouy-dream-work/dream-compiler-fixes/series/0017-sema-a-call-after-an-else-is-put-behind-parentheses.patch,5098,f875ddf3c325b6f8c51882096eab6c19178cdd4dce4583d20569111bfeb39ae5
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0003-std-a-time-limit-ends-the-whole-group-of-a-command-a.patch,vouy-dream-work/dream-compiler-fixes/series/0003-std-a-time-limit-ends-the-whole-group-of-a-command-a.patch,12912,23b0507e9a9e6fc55d8d47389deb15b75339c14945306e9c25d8594ba6711e44
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0018-sema-a-name-with-its-whole-path-gets-a-use.patch,vouy-dream-work/dream-compiler-fixes/series/0018-sema-a-name-with-its-whole-path-gets-a-use.patch,3709,7183a8e688a35172cf4009443af3d66ca91195b2379de9b10292111bf2c7d062
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0012-borrow-what-an-inner-arena-did-not-make-is-given-bac.patch,vouy-dream-work/dream-compiler-fixes/series/0012-borrow-what-an-inner-arena-did-not-make-is-given-bac.patch,6519,b35066d7141d4150b47e158e56bf67650d5ccbc4701d4861f47673dcb5fc9515
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/series/0011-std-a-field-and-a-variant-say-their-name-in-JSON-wit.patch,vouy-dream-work/dream-compiler-fixes/series/0011-std-a-field-and-a-variant-say-their-name-in-JSON-wit.patch,11997,ff6bdb55037bb3126cfd40d8f4a2ffad982af8cf49e1f8508bfc0e7aeadf4a8b
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/uncommitted-main-checkout.diff,vouy-dream-work/dream-compiler-fixes/uncommitted-main-checkout.diff,4449,814bac034b5b05f110457d62187f9e7ff60d45a6df766ace2dee7f6eb2390304
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/uncommitted-compiler-worktree.diff,vouy-dream-work/dream-compiler-fixes/uncommitted-compiler-worktree.diff,138437,46f73b3dacc5ead5b5435af9aec4db77446e172e0334dd6cf572bf6e073fed67
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/LICENSE,vouy-dream-work/dream-compiler-fixes/LICENSE,1061,e776600f641baae3fd37387829b40fe2d7c12d01785dc8b846658b7cbb0342e3
vouy-dream-work.zip,vouy-dream-work/dream-compiler-fixes/all-fixes.diff,vouy-dream-work/dream-compiler-fixes/all-fixes.diff,134879,f5287f0bf64e8d14e3d775c0adfd06ec18ac2d02bdb75255978605085d999fa9
vouy-dream-work.zip,vouy-dream-work/HANDOFF.md,vouy-dream-work/HANDOFF.md,6983,ca76f3730317750e66926b3c6228193d0d0ca537f1a54b604862b7ecbef6c114
vouy-video-0.2.0-source.zip,LICENSE,vouy-video-0.2.0-source/LICENSE,1011,f469c6be9058ed25f3ee5bad9dd11be167119ed1bf24ca1d2687401bc052948f
vouy-video-0.2.0-source.zip,VOUY-Video/.gitattributes,vouy-video-0.2.0-source/VOUY-Video/.gitattributes,147,77a672f55d5dbdab97218bf9eece155ebe07acbf7f94e2b57cab4248deee6ef5
vouy-video-0.2.0-source.zip,VOUY-Video/.gitignore,vouy-video-0.2.0-source/VOUY-Video/.gitignore,61,1ece49adc3d8f7888dafb077f6a649f693ab1b0a9e0805ce13e5047f03b932d7
vouy-video-0.2.0-source.zip,VOUY-Video/Cargo.lock,vouy-video-0.2.0-source/VOUY-Video/Cargo.lock,188603,89df7a5de6f969d1db868dcac3ccde76a12a367d8d0347b97bc5a4a8d0965869
vouy-video-0.2.0-source.zip,VOUY-Video/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/Cargo.toml,6655,614e3c712dcb0e05a454ccd0721a832732e69517b4d1f7539d2cefec82e8433a
vouy-video-0.2.0-source.zip,VOUY-Video/README.md,vouy-video-0.2.0-source/VOUY-Video/README.md,4229,7037ef29540f619ff7ffe966fd6274b8da22ed2689f5def7f3a1b1fb7149f12c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/Cargo.toml,956,b6145dd8e59204145d26d6f93cd8fe38a97699d46cfadcad28b44579f26067d7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/NOTICE.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/NOTICE.md,5550,ccce97064b6c3949bdfdb8329a55d4ae3f618d6d7b98672fadadd3bf07420d4e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/gtcrn.onnx,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/gtcrn.onnx,422179,50f4a1c828be955754e74f57aab56cfab6af45d79e78754ac70d7b92e401eeae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/language.onnx.tight,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/language.onnx.tight,9565927,7d12c33dfc2b36ca4da4c3741ac11abb17d560401052ac066310782fe1cc6e70
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/letters.bz2,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/letters.bz2,80241,ce5fa06a088b711e1d6c5b37ba5f7498791892d16c6bbf3af32b78eb9482ec29
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/prepare_language.py,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/prepare_language.py,8159,bb6a97946d87f6965216ddb5db9c78193d6ab8e9e5e6d065ace10374af3ece9f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/prepare_models.py,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/prepare_models.py,2764,358e9105e45854fdcc055f0e11b6bc77be807666ea3ae75cb42227267a106ab9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/prepare_words.py,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/prepare_words.py,4814,8a8e5dd675021eb08fa8787761e349753e9b8b1865fd8760e70b4944f72f37cd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/silero-vad.onnx,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/silero-vad.onnx,631842,dcac05420e9e0aecea3ad23802e812af9e7f79d6a460dd5a182ec1d35322ab7d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/test/speech.ulaw,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/test/speech.ulaw,80000,a76f2d64cf93ebadbb7a609362b4e8cede012f3c7434f029ebf6ce2233c5dc2e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/test/two-faces.png,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/test/two-faces.png,45902,c287f88f6092f03df8fabed61353fbb8c27b60c656608f391cd4ce27c5c58ce1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/u2netp.onnx,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/u2netp.onnx,2325195,9ae791b44298e0bd4e239ba435bd26659ba949a028b9925296c1e7d6067ea3b4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/words.bz2,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/words.bz2,622369,6736979581dcfde0a8aef243824c2b2ec1c8b05381e0d10a4ae9fc1e78360d9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/assets/yunet.onnx,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/assets/yunet.onnx,123945,fe34ec9f74f15dda73dac616d95e542a2539181770eb3791544ff2a5ffb1580d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant.rs,26300,100c08f127efec2f13e3877770d19b1b600b96a228dc75987b0383925e112ecb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/edits.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/edits.rs,85315,809a1094c1071eaeff8f4e472447fe7588aa78d50366cc722ff4ac0c98219301
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/film.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/film.rs,100351,310ebd3c488b67c33658a9992ecd4e81eddc9c258daabe562d9e351777f16cd3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/guide.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/guide.rs,16539,c425831e6eba13b8fd14317ac8d68a78111e96f4d741da8ea5c6cd135a2afc01
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/help.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/help.rs,9513,74b8e41dd24a23d33222aebbf59a49726ea8d632dff3219343d5e00cf479f9a5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/kinds.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/kinds.rs,54132,30e44833ae3341f147ed57b3e95e76582d5b8afdaf9a726e66ab563df237a04f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/layers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/layers.rs,14250,92472dd4bb456f174d91fd57b51dfb8b6f412ebede011c1ec446d81086497d82
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/looks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/looks.rs,63269,4698d596dfca2a9f1a7bccac40bb59769008acad6c3905129b5f7c0c2baa8285
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/names.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/names.rs,27210,bc72fe23e37a7db08d0a37c83359ac22435fb552281594d254f50e00b79be5ce
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/order.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/order.rs,18571,c281a781a51aaa00d05cad454ba9383a5064dcf74a82e44a3666eaca0397ef5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/repair.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/repair.rs,4679,f1e578cab05ee37345ec244ea19f2ea54842eb5e7056e4789d49f9774aeba3e3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/scope.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/scope.rs,35211,bc1d186b96f5f6063c16fc623bd19303b8790eb594ca88cc0ff57e2a74816998
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/assistant/words.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/assistant/words.rs,45996,c8b98c27832d8a5a588a5055ed0d39a3edde6eb809de36e4355b021e34a9bb38
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/faces.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/faces.rs,4168,2004652bf9182ebf5360937f072fad7a67886a48107757ba57441dac75b45a92
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/lib.rs,9851,a0950e8867d141ee141bfd7ea73e8c406d82abbdf93f6e22955326b03890aa3d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/matte.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/matte.rs,9361,a5e9b833ac4d11b0084e5dd408c1f8aafe6577fbc0cc2832889050a0086059eb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/models.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/models.rs,26468,8beebe4f061deebf387238baf8791a754212585ff2f65da2e6352b194f5ad81d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/models/net.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/models/net.rs,4958,3b555b56d256018fad4290304bdc520ed5d3575a4511865c42dc2753c17d30ed
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/models/tight.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/models/tight.rs,4414,a64ac129d1c65a0c063e01cff97af0d824172fdb14568fe918b1a9aa8ecac924
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners.rs,3394,54db78be3840fca8cd5c06ac7b533a400434db762e0f8b141b4e97b86a11dd70
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/angles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/angles.rs,8629,1fe5875d8638d615dee265c8fd92ebcf7d714bd7716d7b7ae3ee35152f93b117
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/board.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/board.rs,27292,a892603fc861d1f60bab490833778e45bc5fbe5221df0f0dc1990e80184ce461
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/broll.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/broll.rs,7820,d6a46f60d282b93f7b6236a3f2b99ec0b93ffc490b8ca412711fed5be0decf07
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/cards.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/cards.rs,36437,d40a8522dd33dbeef03cfa97928fa42f3d734e86c0a4a52733255e241c661b9f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/cards/board.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/cards/board.rs,13193,2692c2201d978f8335b3c682c2988621327801b80640e54847e5e7c3a0afdbec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/cards/draw.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/cards/draw.rs,58200,2755fff8b83598ae1895b034f1c2bd3e1a32e211c353d18c2b2136c76d1f1fc5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/cards/measure.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/cards/measure.rs,7471,e9b7b82909b473c1012b2230567b26e864d63341d989874742c246d2488dfda1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/cards/theme.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/cards/theme.rs,5381,7cb369b0810a6cd3dfe64fc1549f48f39c2c89e9a9a52b0d6105e0702f6503a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/cards/write.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/cards/write.rs,22276,66191e6de10e2d905e0cc658b5d5e8dafb17405df4cf6596ea44b5aaeb48b383
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/charts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/charts.rs,27364,fa87c7ef4a7bea50297527cbf4f096bf2b09def66e88c1063a9282ff245fc424
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/check.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/check.rs,17094,bc1bb46b568f46bad7393f503c57192f0ce73c5f373ab734afdacd88080371fc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/footage.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/footage.rs,7624,c26c730802c27dbad2727fc8a9a8cc56ba961c840885efa546421f21d4e108ae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/kit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/kit.rs,6953,d901471ddf02fadce61fa4f74f8ba3f6a3c694cbc939812e13a44800ccb8bd2b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/lay.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/lay.rs,28651,1d11216b657d98669bc3322b83df043113b1165977530e17d1a9477d53f00150
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/listen.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/listen.rs,21882,658880682d548bd16f17c4ce2ab63c1e55ed5260aa46a1a5f460e97d723a2f06
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/look.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/look.rs,19263,4cd3fac56b4fd2838035f493429d9dfd1389e1569fdbe656139ee980c99fb6bc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/moments.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/moments.rs,18387,55f06d4fbc8014ff6417e9009d5bd0a75f0fdebfb6af9a9ae149c7f3ca31bc10
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/music.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/music.rs,8779,99e3c923dc055234b908c50c60401403a59823ffa994f01d2f55c59f4fd5ecb4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/presets.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/presets.rs,1240,1af46942b47bf98faa4920987b557981f0cb199a1d7fc543ba375abde38381c2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/publish.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/publish.rs,19137,97fabfdb97f9858b4960c37b9e035e764a707e1c525faf6142a71d41a40a4776
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/quotes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/quotes.rs,6400,b7d4489409b87916cd62a7b060a4b4099c849a31235d7cef49d890086e478256
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/rough.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/rough.rs,67296,fdf7228030e9f0383b690b434d55c4a5a526d714895670b146222c02e7f53ded
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/rough/cast.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/rough/cast.rs,26646,67e5fa33235e10d573b6240e8d486cf1d895c3b83835e28d8bb840595b2f21b3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/rough/glance.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/rough/glance.rs,7405,fcbdb5feaa772c3d16e09a437b78bba4902449f2680c313b6a05ce7d36d198d1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/rough/pace.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/rough/pace.rs,7000,a18512a82dd8ce6a7e85867db93edf220037829067bf663a910a696bf7269070
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/rough/style.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/rough/style.rs,6226,c756e1324bb149fbf95bbc0db36cab26a98caccbd70d95b891e4bfb48a24b6de
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/rough/voice.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/rough/voice.rs,9902,490ad6d74479f9c3d98ecdba7b8e0bc4c1f74aafb2a38f2fc9b99a7de51c2e1e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/sound.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/sound.rs,15030,706bd6a4184ea77ea56a1c54861b6910203863e812cdbfadf647865dcb9319c9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/talk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/talk.rs,28923,b94c8b549543d10d47a8d06288f7d4716b88f44577548e29e20cbde2501eea59
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/text.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/text.rs,8886,4c915af4fa9675af6a85a51d76c7f3d3995d53de57543182cd37d1a3c81869be
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/titles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/titles.rs,10154,b2668202268e17aaf913b8e7777f10989bcfed84ac6fa039147baf7e7e08de3d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/planners/zoom.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/planners/zoom.rs,8644,986ab565103655e6f08b701f544ec0e3a495a72f8c142c575830ff6315e67277
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe.rs,36856,adbfed7aeb199961dbbb2f923f29da7cc23b0f7803dfb7f80ee10b23dce3b68e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe/again.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe/again.rs,11594,9cbd487d99bf04b9a10b41c2a3d24a05df80bf9691d1aacbc0cd7ff66595eeec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe/fit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe/fit.rs,5640,3224a685ded04a6b79b82519473d279a8e3f84829b236a2231df78c3a8742d98
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe/path.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe/path.rs,18790,2e3b9e1767ff09aad2c2719d432f071b38f8a97a6addd16f449dc2f940282876
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe/tests.rs,18212,a1d190b90c2bd9363c292ce7ebb493a013e25b6c4d11f07c9cfb76f75a9aa275
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe/variants.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe/variants.rs,10940,05f945d0595bae629087d2bcefd4b43a4a45ddf0c5ea830fa38b353f04211276
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/reframe/watch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/reframe/watch.rs,14222,4ce95492930b6846928df3c546f114118f6304066b8ed70913dfd9b681b3316a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search.rs,11463,a50bae91acb58dd97b988e618b656eb7eae1ad935282c9e11b21ab5ea919e49b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search/ask.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search/ask.rs,5388,96f2114a7cdc6c69eff6c87ea652f199f7726c75f91ca0a7092997e9126ae65d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search/find.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search/find.rs,30721,381cdae6f57c40512c3569ab6f58069879a64fad6eff0bd692f78f4135349ca0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search/index.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search/index.rs,16720,ed1eff5774edbc9bfa51944fca0bbe95c75846de16d27d64634adfd0544e799f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search/looks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search/looks.rs,13419,12b75b6bfd53252495bca2954f586b3b5ead990dd15807a81f763953b6a7e214
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search/page.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search/page.rs,12401,94a800431fa1e8ed36bcfafbfb98aeaf1edee97369b94b6893d1233eac2c478f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/search/text.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/search/text.rs,13223,2c6976bf1e3abed13d912f4ae0c6088e4ec127fdb2c64e4deaba7093f2d3a7ee
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/shots.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/shots.rs,15593,c811b4e18a00592b18d287f9585f4947592b5190c4fa02cc2e5bbbbfef4796c1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/shots/cuts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/shots/cuts.rs,6475,4b1ad671edc0ca047dec8402e12dc9b0022a0f0f015ca121fbd3a36de1081bdd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/shots/describe.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/shots/describe.rs,17037,4efb0d91f0379cbe87c2632e99e9969d0d90b89c9a6cd965b060cdc2b3ef3fca
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/shots/look.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/shots/look.rs,7287,43eb0cc0428927ef876ccc8bcd242a8dc0050fd6355d0dbf85ec810a427ac422
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/shots/motion.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/shots/motion.rs,7728,f9eaa6547bf34fbec11fd1976a707d7ad5209f7181f68ddc6823c82b34026674
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/shots/overview.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/shots/overview.rs,13610,9a6893a912c75fd24288c5e0386bca7370157cefd0b95084b46bf25c3643c9bf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech.rs,32085,4cabfef21ee2dc40aeedd1bb735b8b70d94b2b1314234557d32ee0937fedf818
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/align.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/align.rs,14676,cedfe1b20dd75f5a632d7ce748d5ecc6d98fc67241cc0552bac028d23d38fca8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/clean.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/clean.rs,6319,333b9a0934b6897466564a96ef5384e4865a2c79f20a8b57f3bcccff8deac275
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/mel.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/mel.rs,3505,d63fc578b29f158ad4870a0d4f088f0ea9ee00cfd1931b1a58f5d10db464afeb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/names.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/names.rs,15500,bd95e0c4b5264f99d94f27d2dfa0e7c96e0f3e631aefdccf7508f3369662b2c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/tongue.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/tongue.rs,9761,05f910ac6403c0d731ca9db3bd5be81fe6013e17e7ecd91680afdfd3191c725c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/vad.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/vad.rs,3829,45e254ce31cce55aae7a86b60a8c01187d39895e3be4101f304988568badc829
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/speech/whisper.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/speech/whisper.rs,26839,d1086267f437e062ee1a482b391fdcc9c1e90d28ceae3558a7d54e7dee1fe13d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/table.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/table.rs,44540,67e568b031c8d98d1a1b2cf693949149c8aea1aa29941b376a0f0f244dbd7bae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/voice.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/voice.rs,13853,02d3dd259c43a0187785cdf7bb77c8dddf168040275b4716081dd243ef4b4e15
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/voice/sounds.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/voice/sounds.rs,27647,c36e6d5a3c18c628d14f4de29bcc65930d31d19fe37d60504234d37ee1fd02b2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/src/voice/text.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/src/voice/text.rs,20728,43cc469de37c6242c9982bb22825b2cf7b232a5e8667a16d7c0c51a933d57d38
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/cards.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/cards.rs,18727,3d967a5d0d712fac6c75ca2f48b4288c7104729ce3db541f985282f8d995e726
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/check.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/check.rs,6357,316aceb1454b912d52d37abc7a931a735b565bf0e108cdaec72b8325c39af8bb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/common/cuts.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/common/cuts.txt,2480,42f22fc95712f6e32beb91c6585032f987468a6ebc4e5c66a0dc3afe56912c69
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/common/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/common/mod.rs,16247,845e53dfba639d00773cfef86af4fa6f62b7f513b821b2309ca7713942955159
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/common/requests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/common/requests.rs,34552,d542393f1947a9a11ed123af03208b02c5624e109ca6e4c415898f196d501aa1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/languages.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/languages.rs,22004,9092d815b2c179fcc642f17869af350ff6d91f12b604c2076b890a0dca12f3c2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/lay.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/lay.rs,5684,8075d8c15da5a7ddf6e144530f9db3e9b4b1082f66aa2890ef94946fc53a599d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/moments.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/moments.rs,20471,6943d302cbadea4b3709a2bae5b76af5b969754e789ad680a5b341f3c0ce11af
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/perception.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/perception.rs,25743,3d2d3f3fcb53140d215ceaabd07a2964301fd9d3bff5ab2f915203f06ddb2a4b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/planning.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/planning.rs,65833,c3bff0a75c7b7805e15f39fe8b3564ec4b77ba45176596771bacb50e33cc914f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/recipes.rs,35463,ed907daa4a73b0f705acebd853f48f0f1c7feaea45f8b898be14f5b7650d3b83
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/wave_one.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/wave_one.rs,5589,beea0f5ac95d8d7056871a7c0e3dba5399071d68e62a631c98feabb9a8b5f6c0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-ai/tests/zoom.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-ai/tests/zoom.rs,4787,c0bb7410b297a72503ae54f711356eae0d95a6b80d8b37aa1ef5039cd7ebc594
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/Cargo.toml,336,be530ecb9418376f67063e6508aaff91524abea85b53c6c398b164339218ecc9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/analysis.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/analysis.rs,7956,512256f9dc185df671a55240ad7487e727dbc6f86af7ee1bdda5ed8a327f2584
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/analysis/beat.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/analysis/beat.rs,23523,bbb71a864aeaf9edbf01ec275ac9624c32c3742d637f403cf0387081fce62e39
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/analysis/sync.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/analysis/sync.rs,8714,612ab93d597cd1570f2ea7be5529969fcd5a66170e37f1eca8722d27c5f51142
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/analysis/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/analysis/tests.rs,9585,33aea677a741c713b19b11a6668d19fe585d37afc082ffa2ca85cf050d9e8232
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/dsp.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/dsp.rs,28873,3d607dfaffa1bdd17b062d77f1db363645f0521b4563362b9946de2fafc10bf3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects.rs,9552,a4dec4eb351de870c49e3effe416879c80252bdaad1de92602ee6a39413adeec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/clean.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/clean.rs,18963,2145314954343c1474150f0d865fa04c10b7572fa8a727c94ac98a843b827508
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/dynamics.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/dynamics.rs,21734,af402687d03f3959659721b07389e559f8dc329d93611cfb3c1c977aeeab1c1b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/pitch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/pitch.rs,4382,92c1f27a57dc3e4b5aa8753bfcd9ceb54f239dfd9238561955cb291538f6a485
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/room.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/room.rs,6403,93faca15c3aaad43f5818409d93346a58466e59fb4b22a309973d9fa64e8d6af
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/space.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/space.rs,21490,f09e68a344991f54aeac7484c3c2b503a54d25a57e6d658a9388759ac4395b70
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/tests.rs,27964,5d0f64fb9b6afb271f53918945c327744c247e45d95fce600502d2158211ced9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/effects/tone.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/effects/tone.rs,8545,0ca014bd659f3e96207800687ae4a62a17f5760d98e4a379b91a1a1cb2ab9650
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/lib.rs,646,a94667dc57d199a841abc4de14f33f0c0c4ee187a5b943e1e76d81eb9b73cac5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/loudness.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/loudness.rs,9403,95ae902a072751d13730024e86b85d5316171e19094a5c4a9a1cd2909eccce36
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/mixer.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/mixer.rs,29777,e269b29c3512af8a535c9719288dd66f6e30c64aa3a11fb44cd535d95cec49c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/mixer/clip.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/mixer/clip.rs,13138,6dc9e4649d529586d4a5ee5032cf8d06a089120058c688d6531ea8c11a521ba7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/mixer/nested.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/mixer/nested.rs,2161,73e3b6bc14854dd787b3be80b439b1d2726a19bdb663d95627c6929b1d3962da
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/mixer/plan.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/mixer/plan.rs,12747,2102d8829be056fe8d4d926bf5f034715a03d7b70f725665d169bae26d6d781d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/mixer/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/mixer/tests.rs,24059,bf8f28445c05a9460797f9419fe8a18fc9c5faf04919724800d73bed3df2c8a5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/output.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/output.rs,5529,cdbf578c346064bcb7da3ac90f72a63cdcba434c195493613dd0581c2cf0a0a3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/stretch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/stretch.rs,43624,abd9b18ce666715f4763fdbc17133592273271c4ff8022490a26a51c73d021a9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/stretch/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/stretch/tests.rs,5515,234054ff1896fa82299b883652256f5ca6fd68017ac61e3195b33b104b1b190f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth.rs,3258,66616c848d107cc424f48deb7e667c2d0a800a5828be612ea6a74eedf1c3a3a8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth/compose.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth/compose.rs,73385,398a256426908474836bb6078eceac09b408eddffad6b78dfe050a50663a0481
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth/dsp.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth/dsp.rs,33108,895bb21b3e202a87d4c806203dbcd282d354a306cc7c3b65e3a83e0112b809b2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth/instruments.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth/instruments.rs,36859,a43da3ce2ea4b6b63b235206d674e9a12ee163b130bc7422e8a2a494d6f5080a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth/mix.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth/mix.rs,10299,f887332e1556adef653091ab90ffbcc148a5cb7102cbd065b75d4a4f440db2ed
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth/sfx.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth/sfx.rs,87456,1833a3181d3293432d95ff75ac1e77277ae9677fb3768a83487fb785e80c9181
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/synth/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/synth/tests.rs,7923,5ce69b8ac0c083f2bd63dcc827e764e3a5f20914eaf127c2d7577df7675c60f0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/testing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/testing.rs,3475,a448bf7f97fa87d582a003193ac2a2b468962b99cd9ee8b7bd906d0f1a5c0e40
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-audio/src/whole.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-audio/src/whole.rs,12826,58c7b3cfb4b308ec6803dc5386696269c9a997c980b0a4eea244eae44bc187c9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/Cargo.toml,592,2c25a36871678cccc481c51cc78a445659d7b5894b7656cf85905d4cbb243a8a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/ai.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/ai.rs,34167,8608c11f956b97a9f0e1afae92142b3adf31d217be9f2b4dd607649882d9362b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/ai/interrupt.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/ai/interrupt.rs,2356,00b43bd3ce1a722c0f908b5f5c09c806368ce0d83224c08263fb2485098d3873
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/ai/terminal.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/ai/terminal.rs,6862,c99984843fc1c99836fc71747eef797dd3511ab70c259610ea959c79d8eb53a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/bridge.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/bridge.rs,25847,4d101fc05ed7f0f0fe92910c1fdac9f600e8e26536b1bcd28dc69a41246a7ffb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/bridge/alone.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/bridge/alone.rs,4693,766706c00ed1692837d85fe19f7064af2a0b7c81ae717d7973ecb045d6f3bbeb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/bridge/http.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/bridge/http.rs,4618,ecf701653c97de4011fff0bbb01f886ee4dad48a102937a4ac9f8f0850eb227d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/bridge/part.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/bridge/part.rs,8298,c6794d4632c226dfeadf56e97478466b3698a27ba560f3604b8c1ead3e67f64b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/bridge/window.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/bridge/window.rs,14315,f605a75f849b86c1f878062b0a4b3f5ba07d36970c4cb3ecd275491518094641
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/connect.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/connect.rs,4146,35deb901cd49147cf7e4b622518ad3924c77f1b9b4ea1116d56d218986c0c2ce
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/lib.rs,29618,27a8b174cbd06774371f64f79ce32aee1f0ba20c9437667c36b0b556946a545f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/main.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/main.rs,368,2dfb28e8482fdb10e46c3f5cbfa9fee16fde1a01609db06db06adbfa57419ed2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/src/script.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/src/script.rs,5326,5643e9f38a22af0e466e21818ab713f6af8de790961bd57c0f95c3e5c62d7c1a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/tests/agent.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/tests/agent.rs,60388,f85674a62499f4ff0852b5dcb9c0d479e3ad6859ace22be567dbc2aedda55b49
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/tests/ai.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/tests/ai.rs,19791,d28de2f6526baadfe1c670c52d5c4bf9b27b68be22b80d6a17692d27c6edfdcf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/tests/convert.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/tests/convert.rs,2097,cc34136afad3375343e9ca0ab80099a4d5408ae154b06fb108c9fcb5f39c6190
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/tests/direct.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/tests/direct.rs,10432,54aefec648cf770d13105b4b1b21d177fd8b046a469f2ee84b24bdf5bf336331
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-cli/tests/parts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-cli/tests/parts.rs,6813,e298df06c3f64def3060461f52f866909da98611b874276fe3225d095ad6f8b7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/Cargo.toml,834,89b05829bee2710d83d2b9fed536b5452a82331770a3a0485487579d030c0f19
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/examples/standin.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/examples/standin.rs,2488,58810dc0e48aafabd8e6bf908c3d15ee46b1a2f35a55139bcce8a362b4f832c3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/activity.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/activity.rs,6945,5163363c291a3aa3fb637e6a7508452e25c41a52df06f1cd9cc2aad60dc912e2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai.rs,34360,be5e166b9160d98bbf23bfbadbbabaa24803399de698c760f2bb082c14dce589
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/anthropic.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/anthropic.rs,12174,f89c3b2e43a2409c91d3f24760767acfd39b0bd99cb5a3b10484305c972d819b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/book.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/book.rs,35169,6284f6c285ff7f711ccaf9ad3d0819946f5b46e1a3b72f67f6b742909a3194c9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/completions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/completions.rs,20785,11aae2373b81f80ce9c87b313f1f97fc28912331e0718102e3b74413915d22f1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/eye.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/eye.rs,3458,5a30762f120a33b7bb5e92bf90fe2f0e32920e009597a361b2becdae7641ef5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/fault.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/fault.rs,20997,066550a7a12cf5428aa3bd8774697ba0e13c7475a64ad736dd199e3f3a7fc978
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/gateway.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/gateway.rs,9555,b937b95e09d5536e8159bd2312fbe8f8f3942b3029a30bfc9b62c6b5e19d88e7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/preset.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/preset.rs,7319,35bcc25c5d76e9a69a899a4655d2f92bd7282f1f379dfb3beff0f0b0c960a4a3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/presets.json,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/presets.json,7346,8121f6e575e7f8ce4c7368d5a953fa9f0d0a801370a6979e6b38fb9d3b083916
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/responses.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/responses.rs,10573,8dd4fb89dcef90690952a1bb691836c9caf8977d3f5c6eae8e0968eef7591745
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/walk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/walk.rs,32686,1f4a72d72018ee3cc51976746695d1074b893e0a10570b2b8ac94988ab3f9c01
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/ai/wire.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/ai/wire.rs,12395,d63bc1256c511c8c1e06bb2cedbb6a63cc140b41c214eb422903d228316b31ee
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client.rs,39615,8d4883c4bcaced89a302870870b6f46a974b1bd454619cd5b7de05746512fb1e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client/http.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client/http.rs,26461,c97cca2e02dc603e295c998bf6f00f2775485fd4b832befd05a236c00ae41b89
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client/import.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client/import.rs,17096,2d3ee517fda7538ccbda2688c97ced03957951d0b11512ac04ebcaf11e34369e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client/link.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client/link.rs,12459,cdbfa279905db957067fa90caad0d53efd132e073be081cfa6d85e1f8e86dcc5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client/manager.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client/manager.rs,29453,ca476b8d3a22b0558e3731dd6daab592517c1e38a07b7733a737709138813cfc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client/oauth.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client/oauth.rs,25911,ba15a7c842f599ae9ac91544ce00c4fa29c12db866cd6417ea96456e3a1e6b69
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/client/stdio.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/client/stdio.rs,18101,3e0400c8512b90cd7a6d2325c55d5ef5b47c5294cc19be6678f5561681b0e9c9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/credentials.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/credentials.rs,15582,1d5ddaa72ab038dffb6fe4c4af93f355761b28ee85466405e87d04922d8dd100
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/identity.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/identity.rs,10049,b5e5f3d20cfebafb7f7af568009764be8bb6a9cd190c9c420f7b71623d533fec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/lib.rs,2983,3ddbc933f57461fd489b4e3ecd02ca36bf6648e33ef6bbc2c9657310079b1a98
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/net.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/net.rs,34670,7a93f9715addfb4244ac4a9950699429e79c1ca27ccc924ada276ac6b637587d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/permissions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/permissions.rs,39183,efdb75b412d5470bd249f4bf543fc8a8da6b1e5b1ce8be0fea83687b1dbbb251
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/programs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/programs.rs,30773,43f9857fc1d3317990ddb0de43aa420e8ba9f6d95b54c2e186789b93c6c4953d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/programs/jsonc.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/programs/jsonc.rs,17053,e85c65071b7ee5f6e825b2a01c4cdd50bc373e440164afeeb4892492cad1e5d8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/programs/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/programs/tests.rs,18018,7ca63f688de0f40ac2901b3bcf71b73aeece3218368432f26f63db79a3dfa599
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/programs/toml.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/programs/toml.rs,18034,782b790cdb8688cefd8e4085d9c643fe0a71ac97236dedd18b59e962f84a6236
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers.rs,7522,42646c36776ab5a8fdbb0b797e15432182b85ba513aeee0d3b2f4d0efcfc1ab9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/chat.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/chat.rs,12980,dce55cd18540039a0b0bfd09296413c4df7c654c0cb014055ca9ec5dc193146b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/chat/anthropic.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/chat/anthropic.rs,11072,0c794629850071e55adcc74373c177a39c503d641997e314ade8b751d52ccad0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/chat/openai.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/chat/openai.rs,12153,823abdebad9b90ec137231dad4b4d8dcda043567399e9ac721914947be86ac33
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/chat/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/chat/tests.rs,19767,07e011bc0766a153a7c50d5a7b44002c2f53afc726ee17c45dfc60bd2fe5dc7c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/chat/vouy.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/chat/vouy.rs,12652,bd113a15030744d5e34731208f056b62105e1140ace8b450b6c79306ba144e21
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/desk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/desk.rs,28647,39d298bc277d377ded4ca814b81394f7589d6f25ed3bccc2f47eeb7b76bd8e4d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/elevenlabs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/elevenlabs.rs,16002,9f141d5b467ec8f747bfa5f26d3d95b8bd9e003f1dda1410e6d19a06f4c362a2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/fal.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/fal.rs,6925,0b84b1d31196707887fc92566dd1105624770287829e18ce1ae9188a45becc6d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/fish.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/fish.rs,7546,d463952852107d3886a19a1e653a2926994441a29962342ff299e3ed3093027b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/google.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/google.rs,12928,d0bb9524fd1be33ecc2d6b5f2e47ce09e665b5654bb72d2360d11180a41eb40e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/hearing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/hearing.rs,5803,f5b0a0fbf4daaedba240500c9adf3a3310cc3f2aef20e8140eaec79132aaf255
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/higgsfield.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/higgsfield.rs,8131,e0e68580d595d636aee539c0d42d58ccfdbadd122063de4c8307b08f85f7d0eb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/kling.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/kling.rs,5164,71a766f30c97c7ab02d087cef2a93144358e07671c05caae2880bb34107c5fb7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/likeness.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/likeness.rs,15318,be88cc84a31dd20305e172a6b850414008e3e3633d31647cfbec7b23f4c79305
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/local.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/local.rs,18360,a80488155fbbe6af36980eeefe7fb3c1689fa697b3fd3fe9f63ab227f8c54e40
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/luma.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/luma.rs,7960,ac834c6d60e39bd46897d0ca2e2f8b06861ee71ed1a991f34fe4368c943c2a5e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/openai.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/openai.rs,6561,ac5f991f0d37e9495f257366f1b473e399adf781daee4d344d43eb32e15c39c1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/replicate.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/replicate.rs,10304,be346cb97c34786716665c53fd14e1c2815d95a2ee7ddf068c5ba13168ef3859
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/runway.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/runway.rs,11582,cc2152fbc94ecadf334d6ca75c47e150f4c5e4886d1a0e5cd412f8fcdce08035
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/stability.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/stability.rs,5511,1b12686b465a1d880bba8756dd96f814ae6bd2296b1728e9b884e4c2ccec4b5d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/providers/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/providers/tests.rs,67348,26c1b8035767f18b454148e23bb2032a59fa93624303606fdd074aebc4e44b36
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/redact.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/redact.rs,7294,c3bb6682eb1a87dc77be4183eb112c2848a37251422a85067d0033d0e783c3f7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/registry.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/registry.rs,5840,b2cd94a9df57af2f7b6affc67e5169b3103bd0d1dfc4f8f3cc97c2365d1db4f8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/settings.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/settings.rs,3239,60b764f900129b37ea7dd6bddb9c5080f26c6622d4ab49ebcb754cb1364d60ff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/sse.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/sse.rs,3601,8cbdc660bbae0934b17cdf06fcb8a120c7fef38cf4fc60dad9c80826fa23addc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/src/testing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/src/testing.rs,8594,d51b214bc3448a79e0ed03d2049bf515f94f0e973e55d94aa27186206369e90c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/tests/ai.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/tests/ai.rs,23396,7f1ff2da1cdbd0cc7648c564f9e536b87fe82ef072b6bc5015a7c10d8138a386
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/tests/common/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/tests/common/mod.rs,1678,7945d0a54d4c44b35f1662f490fc776dc5001caa7d968dccb88d552d540d9b4c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/tests/keys.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/tests/keys.rs,46135,cc1bacc2ee911aae4a6f5fd8ef1b8b2371ca5b68cbc4a6054550ab4f6fdf157a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/tests/servers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/tests/servers.rs,58101,6c92ef6d16d46a1ccb64314da9e0fa4ce067a064a7c5efd1ca0f906af8dadd01
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/tests/standin/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/tests/standin/mod.rs,48618,50d70bb2e4d082d0db355f6a9efde99f4ec2d825a2b0f8b5bdb58811823fafb1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-connect/tests/vouy_app.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-connect/tests/vouy_app.rs,12293,c1671614a266dd185b164310ce19b5f3272aa01ae9d96894fcd47bbb9d87e7b3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/Cargo.toml,292,32b8823a15e758ed213a458752ef78211741397528085904fd3a48c2467ed0a0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/captions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/captions.rs,7758,c7d60b31f7b19845398db056142d3695299e086ae08bdbb270d7abdf93e07bc4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/consent.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/consent.rs,1921,889d6f2ea6a91b8268f4547b3da94a762758eca8c7cae23ef0cb75b9f39c75b1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/control.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/control.rs,83576,5b757ca7a3f17e3e800c9e930d861d849c34a47009b2db13c6160d3f77fbd229
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/control/back.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/control/back.rs,5316,83de4a85f233d64445d2a03447e08ec3ac9c0990b3a82a5e4daaebee7e8f5944
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/control/film.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/control/film.rs,11830,57e508c3130d96b392e956e2d39ab1cec254cdfdf4a1e1165ce5b4bf68e26449
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/control/grown.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/control/grown.rs,6992,400fb181c94b0f21709a98fcea348a911876f2a1f4d4daab61bbe05fdb3eba2b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/edit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/edit.rs,23035,a2e3cf21fbc9a72e708ba5afe6df5d1f59ddcce19502ced08a24301b54fcb482
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/editor.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/editor.rs,34704,531a1ec3b5565755b75fa7dde3cdb086235b3dab214a2635e618b5c05de84571
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/editor/back.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/editor/back.rs,3669,f5a1704893fdce43b981cc7289c8ee05e699da66b0c37fbf2052992cce03c112
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/expr.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/expr.rs,11730,d06bade3cda138e18384faa455da7af45419615d7fbc311a8099e446e7438224
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/lib.rs,649,97ad716790419f773c4b6d652eb2ca99ea631b2ac5c6ff0b615344d911e647fb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/merge.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/merge.rs,12539,b9164b13289eae2297474d0bad6a99ac3521d59e4ae4f096951d92f0f8f6e84f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/model.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/model.rs,55529,26f3cbe0224a150c7987ea885a4bc6cea88acd0f9250ac4eb34d950cb5e84960
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/ops.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/ops.rs,104797,37f1abad499564e7f279a341cbe89f43c55600efa07ea5961ff0010f165055d3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/ops/papers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/ops/papers.rs,28493,174f10ca9b3db730ca4ce8a0f1b7ad2329e64b932db2bca5b5de5ff53a9947db
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/ops/ripple.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/ops/ripple.rs,20014,69ec275802b8f77d412c31a5c2e24c21abc75c9a894f16862dc31bc0cb785122
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/ops/scenes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/ops/scenes.rs,16215,5cebddcd85f3c2cf8bbedf0d5ed695340111db24cd5bc95695bbacd44d85ec08
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/ops/titles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/ops/titles.rs,17164,3a2a2298bab36a16eac2f3510128b067920610ba0e9f41bfd1a5f74c4d707bbd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/papers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/papers.rs,28313,cf882fcecb863d2cbeca712d333f60817a77ebf6d623cddc4232a01974dc7002
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/persist.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/persist.rs,14059,bb8e556738a1b18d47541e4937a6fdad1e316771ed513c4dc294da5f0510305f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/query.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/query.rs,19959,2821660933b8a8344d47c012bb07f98731f3d13399e70a7f304863f55655b3a6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/registry.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/registry.rs,49388,253a8e8dbf4c4148fe83ec3eafc60077ee97b980b16725e63fef29fac9b83d07
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/restore.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/restore.rs,13702,b0ca4b0fb39b966f1fac7e96b75a9811e637e940af8eb0eaba0069f85741cb18
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/time.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/time.rs,5549,d1a1648ff8fc6b537119ed0d94406655ed2f95f4a5fc4fedf58348b940949c48
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/touch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/touch.rs,23531,7cf8981abda952e41d7dfd9cbd0bbb4c1f03aed66f790d63769fcdc262c337c2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/touch/account.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/touch/account.rs,43164,242b4498f9510e857c2f67a46126f3d5f144ccf2cbcc3b54ccac4394858ece8f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/touch/kept.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/touch/kept.rs,10773,923ecd8ab99542d8b1f3066f6f5e50b40fe8d1e5465dd92cd0dcd80ab310566e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/src/value.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/src/value.rs,15294,6adc022da97ce3f788dee05e91b29b8fff587e2c983ad12699fa0e67018009c9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/account.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/account.rs,8759,5ae899a18704a6a9dd76737c4db4d01c5d13b289f83910f213a1553a4eaf61c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/back.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/back.rs,8786,60d56313d562055bebb0909e5350d5dbe96a240f4f39ac905cc24057167919e1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/borders.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/borders.rs,14033,709b6823a753219a7a7fe025ceb726001d6cbac760a1f6a9357a21225c6a17fa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/control.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/control.rs,57572,11c997e0260979db4dab08004ac32319fac300d8658bc8339b90ee074ad820dc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/control_checked.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/control_checked.rs,11325,88892dffa50b7879d1a8803a9c490fac1fde355b69af9c30fab3d8391e00b1bb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/control_film.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/control_film.rs,10026,c37553b92bbf7e107796bfbd0ecc019cd2562808f86ae7c24e58271e03d43c57
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/data/film-0.1.0.vvproj,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/data/film-0.1.0.vvproj,8952,5ab612820e2cf8d6768e218f01f822941d5cf64a31930ef8ad464af85240c399
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/editing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/editing.rs,39005,9a4d63904556e1d9c6f88989e5bf5e03daa36036487007c61d2b6f2a7528ecc6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/files.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/files.rs,24807,ac52bb01af2a826268c5e708efadf3e0b95371abfdb4a1aa9facac7a5ad523bc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/grown.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/grown.rs,27329,ccdbe41c9e801565652765a23637eca6d8c457f54424b252bf7ac41181b021b0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/papers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/papers.rs,51781,438bdb854e5301c793bea0aaa4b966d2e3619a3b107d02b38d3f967f922a1256
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/random.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/random.rs,34950,428cf8c7ae3adc03b9357b2b02b839bd5ffbfcd1271ca23a7e4e91dfa38fb5c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/reading/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/reading/mod.rs,10753,70ca7b9c92a53d564e56bd115cb589395ca014923dd0747bd07ce1a64a54b0ba
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/ripple.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/ripple.rs,23411,cc2ead735e1ca0ae0907795c4fa54d8d351a38bd709dcdbe8d8cb8de2d505c8f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/shapes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/shapes.rs,36089,4ba8d69740a619d22f32fcd4a09ea71fd51edc9b3fdfe1265cec34d898a29b14
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-core/tests/window_needs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-core/tests/window_needs.rs,20175,b552816023a5df6e913db9fd69e7d100ea83bef16b0e9b586748c76c24484bb6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/Cargo.toml,633,17625de89a03aeac4268e6be09c10dedfc056b4fee2a697b0413d268390eeec1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/desk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/desk.rs,1278,a44b3dfd3e2042ac83ccf491a5042f0be1d9003a049e7c547ad3b2c33f8874c1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/generate.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/generate.rs,20628,1f4ad03c9cd2546cf11704b31a8c89100669dd1d295025d9cb38270330c1ded4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/mod.rs,6764,875f7d09569ff86fcc23a8c1b6be370f1666ffc579b72ea095c4d7c1e8dde1d7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/step.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/step.rs,28019,a0cf61b5d44b7b4f7d505e019602fc16efa6caf4e94d3d7f690cf4036f6dd5bf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/talk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/talk.rs,32763,7cde4f2efe3c75da3063956af6fed67f2d2dbdb48f57162ef724715a87d9ed49
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/talk/film.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/talk/film.rs,6738,4bc17b9958852f584127f8c1bcb55bb146c7e315daa1bfa6aab14e19e2b68f5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/assistant/words.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/assistant/words.rs,3190,c1e24119b181400a8c1c997c0ef2a2b0864ac2d83aef91b7abe2b8e8d99b401a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/agents.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/agents.rs,23818,8a24d72debf4649cbf101bba40aa538735388d35c774a911d3ade4f59f5695c6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/control.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/control.rs,16750,1d2a05ef1a209fddeb322a375e028fa1f9ecd9c1f49bbccc8dcb8b7f84605244
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/mod.rs,14718,815572fbb37a3673803d8bc32d53bd2b5422e6f2681116b68ed9cd3211964cb8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/own/form.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/own/form.rs,27343,3e63b68c25fcb65491cb382df8149ef61cab29cd62321bb02f53835de4b7e0d8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/own/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/own/mod.rs,7458,e72cc4d53ef96614cc1044b750afb5fb26f1b6e122a193e9e62f231aa6ca074b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/own/page.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/own/page.rs,43335,8d046629d38df23c9fd3a352789dfff760ea8e382df550aded9eacfee63cbae8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/own/setup.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/own/setup.rs,18807,b9b50178377eae86a6a81f2eac4f63219c0fac33ce40099c2156f2fc316c979e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/question.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/question.rs,5445,4b43700d24301bc9799dd10a24873a2e5cb7780d9b5506ee719d0635b0c45b2a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/servers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/servers.rs,24723,7a97727971aaa8267a798672241fd3099712199f310b57a4bef14c806320210a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/connections/services.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/connections/services.rs,16694,3e55abd2e683f6f4290da8187f194fe389a81ce83f0d9d80c3338547c9472667
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/film.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/film.rs,6070,db9855baba1654b30151dca8a8cb6394c5299393d3f6ad298eee7aa51d66b6b5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/gets.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/gets.rs,7535,88f48b3343bd394ecd838a345fcd7cb99c668ca7da6284269933fe2942b2577b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/live.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/live.rs,10767,e3ffb9b4ef706ca32c2a8645c7a2dd5683cec48e7c14ea2d9bc71327a288fa4a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/messages.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/messages.rs,5950,3857e73d90743ca0b8aaf81083317b4f66b0442e3b241df5b93d4209828c32b7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/mod.rs,30697,49a4edc3da3b62541382a31bfa95f212d7aade6b76dcb4aaf051d1341d837a33
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/offers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/offers.rs,11282,f2cde1b1c4f44ee36d919bd74ead0f506ffdd913998e1bfbb00c65050143d28c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/questions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/questions.rs,13186,ffaef2c14666db5e07b9403fc01250cdecd70b7bbf1b16395889c692b90a22ed
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/sheet.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/sheet.rs,28921,8de2d181a1d100ba0faef160482420657ea4935e2f432857cc5bb8fb1621267d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/steps.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/steps.rs,30045,517339367a35ef80a9160193e319b9f42a1b6a8c96ffb8d158ec5b4f1245c843
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/switch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/switch.rs,15535,daf5e19f347dd690f7943068d86e442eab3bbf22de230137857ccd0f615948c3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/talk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/talk.rs,25884,a075eac77c52e9dcaa05d95566df858948d82d698c73d9188feab0b1de1aa01b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/control/tests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/control/tests.rs,15751,8e8f351dc985cc404ab033e8e9d63d9625ffc847f2c850180c5b41681ecbf605
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/lib.rs,569,08e4f8d4d4dab6f15624f2c88a096fde8ce65dc8157329240e76ab2288f1bc9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/since/acts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/since/acts.rs,11659,1673fc4fe3a1bed47ee595e96e74db5198ab00d0a35b202ff4c1c56c58c2674a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/since/column.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/since/column.rs,34746,96f79b633eee5bd75e8bd7406e12431496c626401b55f79df191308fd42ee973
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/since/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/since/mod.rs,6359,fb0b981478d2279a2f919f059633215d6cd087cfdda36af97cdea5a069832333
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/since/model.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/since/model.rs,19311,5bd0435b45a0cb421974551f8808391fc13ef763e2f33b794f91919faefcb608
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/since/play.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/since/play.rs,5130,68c064f971ad097b47306df2849bee64b50108be8e93e6694231318069429b8d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-ai/src/since/shots.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-ai/src/since/shots.rs,5286,504aba2ccc29847f6d27b1a0f40c5ef1f481c0165c18860df740890336b91cf7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/Cargo.toml,851,a1d189ab809214eb92c23af86dd6191140068859c53d18132dbfdfd1450fb971
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/fonts/Geist-Medium.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/fonts/Geist-Medium.ttf,127660,a611cc6c46d5d4276a0a48eaa74515770ef05370ed532110a3e555e1840fdc05
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/fonts/Geist-Regular.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/fonts/Geist-Regular.ttf,126048,bcfc822b25d278866568521de92385dc99b40bd2c3e99db954683d54bf600e70
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/fonts/Geist-SemiBold.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/fonts/Geist-SemiBold.ttf,127872,a79334bea16e53922ead1025dc56417df7a01870f07727189f85c57a7ecd8fd1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/fonts/GeistMono-Medium.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/fonts/GeistMono-Medium.ttf,149328,dabddae108229b0e8e7602d27039bd86dd44ac051f920d76d71143399562e3b0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/fonts/GeistMono-Regular.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/fonts/GeistMono-Regular.ttf,148516,73abdbd4a4ec5fbe687fe01a6dd4e6113d8586cf70fa8b1649c954241db5a880
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/3d-cube-sphere.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/3d-cube-sphere.svg,523,925ae756c8d56a4f0df568f0586c186c4846c1dec20563d526f1caeb9cb33881
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/OWN-ICONS.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/OWN-ICONS.txt,470,2c10c51e67aff1d326e73aeb32510b9ba537764221220e3b6b70f6f71356c5d2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/activity.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/activity.svg,217,a9cc85e96ef87f4b695a3da0b29c30aec08562fd80afd71e1480560f9ee971a8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/adjustments-alt.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/adjustments-alt.svg,397,3b3fb225ed161d2a8b396f6f6e18df56c1b5c4c3f76d612d579ab3262c5da05c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/adjustments-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/adjustments-horizontal.svg,450,815c01630fded1bb4497363f94a93c0aea40dc58ef97ec0ade2b2e724182aea5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/adjustments.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/adjustments.svg,437,68dffafb86718041747134a35df91597adbbb8b37b8e9e6297b4167a05ef9195
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/alert-circle.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/alert-circle.svg,271,4500eb8dd56c0a59f3877fa5b22ed2989a863860d0e550553f7b04b479d36c87
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/align-center.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/align-center.svg,246,002ea32bd9824199f66c6df79ba6ee723b654a1d0605e3f179a61e1280a32772
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/align-justified.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/align-justified.svg,247,e3531ae4b34f98c302756618a03dcab8fcbc31638b43af6e8222920c16deb7fd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/align-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/align-left.svg,247,4a339b6808f0e2ad43fe750a19f13dff181a9b9b4217b1eeb22e0c27858f34d9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/align-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/align-right.svg,248,f4c03ddd0ebc817c1bb35c669a7b7e6c2d2e1c50cfbd05c9b297342964eaa653
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/api.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/api.svg,322,c27a80e28ebe6921df9d092efbf72a6191a82105b57b7c19a65be63045b0c716
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/archive.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/archive.svg,342,d6d16563d29894c675c4de560567aa51ff763b21a6bdcd927baa9c33ccb7314a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-autofit-width.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-autofit-width.svg,331,23a553d8f7ce3726208b7d11a9b995a2895723d4aba12ca70c6986a3a58b7ce9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-back-up.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-back-up.svg,247,d2e065160c45158d2535cde237431c22c1ffcda9f41e53f7e3cd4f0de3ffbc65
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-left.svg,269,c55d4af55a170f1dfee352ff7423d027613e59c4c798bbe70704a2b9c0394847
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-right.svg,274,8ff755d21cb98c4493d3c1f9da98dcbb128828bd33fadbb6e8c9fb5e83638d21
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-to-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-to-left.svg,271,e3df1c76fd5ef17db436f5cbbe55470ae7a1c43d62c4b28c4f5c69dfe31e4061
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-to-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-bar-to-right.svg,275,5de034f0ecdbdd78774062366ef471d4c0f5e820d90dfacbd8fddcd7b46ec738
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-down.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-down.svg,248,739217a8f8a792f12a007da36caaaa6ac59c9d74d7b66264cb33a0fdf2cdebd7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-left.svg,247,7514b09e508b6e89a98afd02da2cc35117ae18c884669120b18350a6adeff845
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-right.svg,248,f5f926ac0e309e39ec03a76859b2769797c414817d17c4d025d7a446e8a08423
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrow-up.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrow-up.svg,250,d5375f37da3d0e3da7823a4eb0e754a9e71958f28531a4098ba53f5cbef5332d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-horizontal.svg,255,b5a2e97dc84ee0caa0ec3b564e775fee78ab840b02737bc6b7cf12f2c132dd53
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-maximize.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-maximize.svg,373,8172969282e518132d79c73f10f04cba3d6da2d8c2afaf117ba67328cedbfc4e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-minimize.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-minimize.svg,372,6e4214d2fd86ba6a18826630db5196cdcf154189c5d94794d9970a428d44dbfb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-move-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-move-horizontal.svg,272,bfd0a30d8f4d5e18fa93000274d4435be38a8c2f918e3710bf3256c4e6a6aea0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-move-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-move-vertical.svg,275,0db31559700a85672f01f2e77e7cd70a4d062308c581c5b29d44ddfe65e8dc18
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-move.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-move.svg,365,24e2144c9b6dd5d7c869ac64ea4e9713b2b42177199c4995bc6e21efcfcfa769
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-shuffle.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-shuffle.svg,359,ff222ca0ee42d5564603f6adda924034a7ba2113a896095392f6c45a706384a5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/arrows-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/arrows-vertical.svg,255,57074e5e4ecd81a24b56dea418d2a280bbcbadeb64a897e88bcee03cd5a54545
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/artboard.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/artboard.svg,438,ec33b1bd9ee42fbafc75e482d32e6b490e8ed4540980c9273fc56322bd9a7a73
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/aspect-ratio.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/aspect-ratio.svg,317,8fbfb03efe28b50a73c92a5b809a9bea6213fefd972c869e4da489d1dcbccce7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/background.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/background.svg,299,e1828a4849890de78ef94ff5cab884db2ebf1f9a914c517161ca0d0488e7f43e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/backspace.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/backspace.svg,302,bad24733d5e979ee58ced01c6b5ce2dd0b299f7d90d394d53a6e342612fe2e31
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/badge-cc.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/badge-cc.svg,390,64cb879b4f5d6b13d79c09f31cf32ff904557752660f33e9b1667e104afc540d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/bell-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/bell-off.svg,384,cba893f577f14ef77a46ed9fc8f82f4ef3c95948823d6763fa663596c923d296
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/bell.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/bell.svg,316,1acfe5960bc75eff69e7775594dfbb0f79da13642a77bc5558663f1f2979ce4f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/blade.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/blade.svg,715,02bc389f76061501ae4f3e08e20f4b547823b43f891e3a7630a927f6ae0385c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/blur.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/blur.svg,391,aeb7b0e3d8a7c4998a605040603eb4da32f70ea394de7ed9c414e5645a40d3be
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/bold.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/bold.svg,270,01c48bedcdeec2229428ebef3179e644e6d545226e6b8264849f5af43df74965
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/bolt.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/bolt.svg,229,128b7c3b5cc77b7cc908897b44be4d30b6a50c8862aaaa4de36af7e844f564ea
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/book.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/book.svg,336,513068ec7cffa4ab865883f24bcb431ba1af5075ebec6fc3d7cb6e232d8fe3aa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/bookmark.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/bookmark.svg,248,1317f9b73db37fee4c1e24534286b6ee4105e2a738b43e7dab61e645b3083675
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/border-corners.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/border-corners.svg,330,3d1be32831a26e8ab58630bcccd32d1eb8742717183561356f7b2971fc49b81a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/box-multiple.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/box-multiple.svg,350,69195ddb4f912574b8cc0095c7c6b01985678451454f9854e6bc64d19571ffa4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/box.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/box.svg,309,cfdb8d58a075a0ca33f16ee73956ffd70278271cafa65ac3937665982f91eaa9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/braces.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/braces.svg,339,b83e8100729d0bfc52f63b7e6b139e017471c4a9bbdd43442dff95484d8ec777
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/brackets-contain.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/brackets-contain.svg,296,d020393e807366a87843df8daa658b56bf15ed992fb5c813c5ebaea16a97bd54
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/brand-github.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/brand-github.svg,486,f540105ad6873ba66c189c4231518129f995c6fbc8bc6ee66ad16a19a256ff06
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/brand-youtube.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/brand-youtube.svg,301,ae04bb05d2821af210e9fd9ecf267bf04556da3bde462894c051cc45227ebb9f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/brightness.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/brightness.svg,420,c752b88a47a753d3d10a4fc10ea6d50cff633a18a80ca89835ae02095ea3691a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/brush.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/brush.svg,336,c1f186f2c18a3108d8ac4d067cebe5947a0960aef9c430caaf333ad6c4bccbe5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/busy-arc.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/busy-arc.svg,222,ec10772e6ea2fb9e93c56fd8d1d47f7fbdc7c103797da57a6221f5ad6e3b4552
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/busy-ring.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/busy-ring.svg,213,7e87fcd89e9405db03b9df34cba68e0235c3863b9735cee1a6eca6d237566396
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/calendar.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/calendar.svg,329,66b18d67c906398c5e99be9e6187f677d42ec1156b4fe0068663f3948342d925
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/camera.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/camera.svg,377,bd44db0e952d018b063a6024eb4e6acc64255463ec29b0db56e9c4eaae0f9217
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/captions.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/captions.svg,390,64cb879b4f5d6b13d79c09f31cf32ff904557752660f33e9b1667e104afc540d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/category-2.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/category-2.svg,332,f4fbc90a03796f810d0d173127b1aafabab150778e74a83ce72b4fe6b4a399a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/category.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/category.svg,315,902efc6d7599680f3d4767730b6c033f034b8b3c3b6ff650322c0e41764e0489
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chart-area-line.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chart-area-line.svg,262,7f752f905c475d1e1354c8c9adef0364849986a224589758dba82f593ac86385
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chart-bar.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chart-bar.svg,472,c47e69f7460552df7a72ddf50fcc55f6d22ef735a4778cd926c15054b248eb91
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chart-dots.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chart-dots.svg,415,0b9ec082f8ab6de4ab3f28a74d0574835f6d87d6abe87191d1d9ea51806ef63a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chart-histogram.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chart-histogram.svg,322,a247ae5497eec81d10a1d8aca7219fed5ce0fb754dee58beba6e1be9f5d971a2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chart-line.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chart-line.svg,239,0b4e35fe9581613943fc7a6fbf7046cb92fdf7aa2feba38cde85141a23cf67d1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/check.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/check.svg,210,2522e300d68d1c87e992fffbbc65b1dec811d377cbe339de3d082552132dba0d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chevron-down.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chevron-down.svg,207,b1ec0898b88ff008bb89f5bb7ba1d0343fabbb376a5530727d31c8654cb7572e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chevron-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chevron-left.svg,208,57286580dbb8f5d60902bcf00e05b35f6c5e551e3b3cf44a6fd2c58704af1397
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chevron-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chevron-right.svg,207,bea0bffba6f86aef8b258218ef57b1ae333136222bca57c48d21f21ea5def378
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chevron-up.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chevron-up.svg,208,883df8db6c1603a9bac5b07efbdf71ce79d890c2357c8ec544feb8e5e282bcda
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chevrons-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chevrons-left.svg,234,bee6c8a74b0a1acdd4ecc5e9f1af450d774a6d5dae3c1cd5351fb2198e774748
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/chevrons-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/chevrons-right.svg,233,a0467651c0b97411bf42ddddae2125babe9037461099a12d7265d5baa12ad97e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle-check.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle-check.svg,256,2358966b4f660ca4e0e41c6af44458323011349eea429a5e2f0deb1a7af4d1ae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle-dashed.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle-dashed.svg,530,fed8fd261e0c9734721194090e9cd2acb2ec1b1938d78f9be93789f84078898c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle-dot.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle-dot.svg,277,06a7e4511f8b93acb28d73751a00d8676b35bbcd3e33da9ad765af6f2ddd86be
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle-letter-s.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle-letter-s.svg,351,9d549119564d3e59c87639a83cfd6f5c211a0bb872d082b905c71d7548a3a51e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle-plus.svg,268,f04a80b2499a5039670c0023b47d68e3573f393a6cecb0b4bd5eb56778b26e25
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle-x.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle-x.svg,262,301e3d19976c8c024f479889b4c50a2822283c6681b69662d861a961ffe98c9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/circle.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/circle.svg,230,63379036d1afd135deeb8112d103ef1bf9f957a1a19664da234036402bb9209f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/clipboard-list.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/clipboard-list.svg,445,da9a5819ac9da4117d908dfb0b5ede2411006688c296313397cd3e4907e7bd4f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/clipboard-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/clipboard-plus.svg,395,c75208a29986c53eee82e86a61de550fb4a71acf53afe659d9f4dbdd61826a2b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/clipboard.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/clipboard.svg,355,faa2c744b615c184da4721886366465ccdf79aebb6d3643128b03dff81760d7c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/clock-hour-4.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/clock-hour-4.svg,271,002c6813174c4a6324fc82bda6fdfcfad2cb0cac37f863a787925d23d6ddfc25
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/clock.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/clock.svg,253,3f6fe521b765d4607ccea591101cffa010a8ce7d65bee185432818d48f8b63e2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/cloud-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/cloud-off.svg,517,bc9134f0b6a35e1c7cbc24d8426f31aabe43513798b92675810bfe8c93607a9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/cloud.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/cloud.svg,453,5e9e7fe8466545ac840e302342163250f6b40fecfd7c35aec1c10ffe0c9a96d0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/code.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/code.svg,256,f75354d29bbb118e00c4215f3755228e86f408407b4540b81ed8aea4b2e454db
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/color-filter.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/color-filter.svg,478,1109f827810c7d867d8e142153b9a38cbfb1088a9ff2f0329f0bc2101ba5e837
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/color-picker.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/color-picker.svg,288,d79722768e7078592ad711388b07c5da3fdf60d586fb0e6c4c76bba09d722c99
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/color-swatch-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/color-swatch-off.svg,474,ba7fe51d1e00f511ce1adc534c80bfd404ac0066f26c53d76a83168da99bff5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/color-swatch.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/color-swatch.svg,416,d7afd653f5ce58460615ff48bc127a79cc2589b60d0d3aaa22f27a53004e1dd3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/command.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/command.svg,272,f8fde06256d6a7f7ff0adb27800d792f35f5de865fcd0cd27eef32811c1afae4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/contrast.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/contrast.svg,267,cd622e26922100a3c820434dfd8066bc441442712addfd942cd74e4bd55979a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/copy-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/copy-plus.svg,491,b57531e7368a8902262d7a54ebd3f2ea349fb722ef40c46b031b2571ac7fdaa9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/copy.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/copy.svg,459,05f1197ea2f42c41d212d6cb376ed3e0430bc4c86a086f6f86d4db95742c3c73
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/cpu.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/cpu.svg,462,2fef09e02fd86b724561fdfb91d17627e22d6ead67ac7ac4a14917f1e1e5dcb1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/crop-16-9.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/crop-16-9.svg,273,a4ad163cbe9e203b7b8ab9c58ae0c43e7ab39ab38e0d0fba762edbc182758a94
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/crop-landscape.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/crop-landscape.svg,272,fa5de94fe9f198b7672131ceeac9dfa04feacba90429de14089bba62885bedd7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/crop-portrait.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/crop-portrait.svg,272,37e7d9f30decda9e59da3fb996ffacbcf2c0a23373c81ed7b89fc1fdc04be4c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/crop-square.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/crop-square.svg,274,5ad30709c57bd1b9fcac0b0a14c407766328ffb0f6ef1059f5616b39d2cba167
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/crop.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/crop.svg,254,de2c584a5333396f5bdd6ab41426c27b42bb10ddf053c85f0323e87650453bd4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/cube.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/cube.svg,489,4c47e583c4f4472764d8eacf01a7f72ec25a5c950150b269a6b2643defac64d2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/cut.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/cut.svg,337,7291920415c1b6c597e6be779070e8dd79b03dc84973b23a72f2a63cd7dda14c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/dashboard.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/dashboard.svg,530,cb7e2a649b578210a52cc0f088297eb6930f848e77cf9a692a01572fc758c095
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/database.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/database.svg,302,a743f7deba7355031a9dbd9af386b74abbf6e6017f5ad5590a35c51a632e3b95
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/deselect.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/deselect.svg,575,711833aac997d60eddfeaf707da447029309f6ed18b555bd6260b077c0cfba87
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/device-desktop.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/device-desktop.svg,331,52c9c0eeedf98fad3127c1abf383045028e34c368379e21ea86bc8e6e20ad89d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/device-mobile.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/device-mobile.svg,311,84b3fbe6e7ba902b2deb42d84fd0084833271be3e9ecb146cbf6771c1bfec208
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/device-tv.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/device-tv.svg,300,78e110ee641770f6781c5578959929a3845c91c16b4e3a2b8ec39136c7ceebbe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/dots-circle-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/dots-circle-horizontal.svg,301,3113cfb04b1a1c5c536eca12a19b50403677e620fba615ddbfdce77edf13bbe8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/dots-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/dots-vertical.svg,322,ea8a1f3098857c60de2ecbbd2c1fa6285283831778c0fbb71885b5ebcb2b763e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/dots.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/dots.svg,322,b1e76966eb5f191c096cccabdfb4a1eb25fbd2544e8b8e9ba3b1495aec292307
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/download.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/download.svg,284,9a7e5e7d9676cc56a76d553cea3cfdc127084f6a2e7cdd17cab92f7dbcb92772
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/droplet.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/droplet.svg,405,8740fd0115e0eacf30a089b650531aed7a6c8458d38a80df8498fbe8514eb78e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ear-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ear-off.svg,415,a9668e88b1de025f09a4975b7821ac20a2ee77c67782003b1ce323942f494e77
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ear.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ear.svg,305,30a695a5f68052c26334a22ea516914d345478730f603be773fd45f7a786359f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ease-in-control-point.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ease-in-control-point.svg,306,0047db9c5895aa24e052d8f07ceec96148d0ed68d1600d604101362cf2d7acbe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ease-in-out.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ease-in-out.svg,217,aa737c41a50ef7eed0cd3dcd30b08ba822136f2b101dbe5dd3a182affcc8f421
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ease-in.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ease-in.svg,217,5490cfdf84e1e9d3cf1e42445f61c2260fc28bb67f85f85ffa5ee25e7140c7a7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ease-out.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ease-out.svg,213,6633fb9baa32bf49de2e76520bc487b6f4b3e73050ee93025d2c560ef449d693
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/edit.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/edit.svg,354,c8afb4748ac4891db6f517f9860f957d55a16279d795fca5df1463061750c5a2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/effects.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/effects.svg,392,22de13c6676e4656d64329903809a318077b298b1a8b8ee27bdda7cb14a05662
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/equal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/equal.svg,222,2ec6014c63f89e4d925faffc6d9ea1fec98d46362ae2046b3e5a53119d3ee529
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/eraser.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/eraser.svg,319,5d9d0ad682e42f729009cd3d9c14a7224bbcd7bc67e739881e4c54a741411394
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/export.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/export.svg,319,4e2b7def64ba66460aa8ecf0e066ce476b4f0e97278a5606941cf7681cb86196
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/external-link.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/external-link.svg,299,2ad39ac70fb8ab220da8b8d37ae7564b2ba304d140d77f11c03cd3e7995126e3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/eye-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/eye-off.svg,459,55b8ade9a02e0ba8f532fd5d31e80a3e9909c8b1821af4376a76aa56d7e5656c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/eye.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/eye.svg,322,20fa034834ce31399dc715a6d1725bfca211249209acfff3d018fe21adc2ae3b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file-export.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file-export.svg,307,823970bdd49e3cba8e0617af3e8cc3b1f89c8e95d0e1386ee34b22b280302939
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file-import.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file-import.svg,306,7b8d45657beddb66f125e0b81f4e311ccaa426262bc383a4044ce5cd6946be9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file-off.svg,271,354453a03193fe9b6031ecc63371d139d740daf4cafc1a21d67cfdd0fc9aac9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file-plus.svg,341,01551f7f8bab366dd79252a3a8cc103efb2b093ddc2f037e24643e5e9ded4a09
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file-text.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file-text.svg,360,f51125466ceb32992c8a656fe2b8d662372a9899b1fe8d4b3514c08162ebb240
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file-time.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file-time.svg,376,11dffe667d011f8b5409587a7ddb42c5429e49c4e32125c62b170d70826a6132
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/file.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/file.svg,298,9975500beb8d38f02c1eece25e3157d642702f60a4c66dabb9d7c14fbf2bdff6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/files.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/files.svg,371,9bc1e62d7b286d8dbef55298d64a11c011feebdf46edf0727c3fe306f3b39840
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/filter.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/filter.svg,296,d331ace0f42076d96724eb88a2e0f8ec1676e5d9c4ea670c62f3529167d902b9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/flag-3.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/flag-3.svg,228,9518f033605c11f520c30ac0081ef9d23bde04be9a31cad178b3a98282690937
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/flag.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/flag.svg,281,86631d2b340bd25cee854cdfa0a118012ef42120de798f07d5727bc85bb778d4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/flip-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/flip-horizontal.svg,269,677927c5b15f62b468da3029b25ab26ba0cc5742c387d1b31b1b760b13ff1b44
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/flip-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/flip-vertical.svg,269,a9a4d37de806f3179a6757215f368c197e70efd4df4358bda46bb94ecbf992da
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/focus-centered.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/focus-centered.svg,373,a18381dc90e0b435c017f8d843cbaa2166d173e41bc3ce1679346a1019d66ddf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/focus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/focus.svg,381,b6ad8ffc306a5d6ee625e72bf6882273698ebeebd56da27da1b8c74f0e8eef46
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/folder-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/folder-off.svg,296,4afaf1dc9d7057008aeb655647ac478d1857996a0acdd64cadf4eedfd44a07c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/folder-open.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/folder-open.svg,363,83f91d981a2847807ef5d58d90ff55c4d7bff1279baefd60f65a5801370efd01
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/folder-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/folder-plus.svg,304,29c03281a4699959545bc94fb3ddfaf2c64d4d53930cfccbe6d24d857776492b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/folder.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/folder.svg,276,f8ec5f72e00ba93f91bbbf02b03cb765b324d6708b70ffe32c54d4b8861e71a0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/fullscreen.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/fullscreen.svg,326,8c20d8913f7867736b2d70d3d1060d340f71ed8d591d3ca416d897f50083e27c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/gauge.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/gauge.svg,344,75b450184bde9924330c9af19df4baffe16f53c7269be6b07fc049bb1159215b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/ghost-2.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/ghost-2.svg,402,9ec0e6d87a519d08c3f053a8d510dfaaffc2af99d87b18eb111208a986f9cf20
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/grid-dots.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/grid-dots.svg,599,26c81c17f8f8ff56107efdda3a600d854e7d910ec1aee0b0859bbb80031b7005
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/grid-lines.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/grid-lines.svg,260,7019c63d96f09a2f973972ab90b37d977d271743ffcb4d3bec0bbd4258851328
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/grip-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/grip-horizontal.svg,459,ae7881dcd18a1dc280249d5419918e1b652d3e4da8835e5189ed7ee64f10f7de
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/grip-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/grip-vertical.svg,459,46f370b6b905044bd86206d63f6b410ffa45b1e875c2368806966636b44a93df
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/hand.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/hand.svg,528,5d1829d0213882f966b16b45694e04c7228deeda91a7d90e47a7c7085cbfb6f9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/headphones.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/headphones.svg,398,bd942f6a23619050908c0f4d13ff18f91fa0f59b6bcca113b185bc7c61b8ee69
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/heart.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/heart.svg,270,9669e1c6b6046e3b69f6dac5ad0b55bcc5f7e8a1a40ca4e475b341565725c96c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/help.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/help.svg,320,7aad908635353be4527c1b5ca5ed08be88a936fef465247ed3766b2e2277f80e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/history.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/history.svg,270,12500248b268d4af9566e5cacb47156e21d59b699c6ce7b5e52ccbeb4575737f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/home.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/home.svg,325,9e307f7094fc1fb124ff367c662be87838b2ede3d0032bc92feeb179f933408d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/hourglass.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/hourglass.svg,368,c73d3dc4a6e6d990ca2c8a4c9d102baed08fdc1de65160e8d74eaf3f30fb5d32
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/import.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/import.svg,306,7b8d45657beddb66f125e0b81f4e311ccaa426262bc383a4044ce5cd6946be9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/info.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/info.svg,275,e451aa6ae17d834ef884b19ad25cccb9dc1ecd3759def19c900c75c69736f1a1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/italic.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/italic.svg,247,8573cdfd638cfc3e27e971885ec5e5e01fce6ce20d456c1da72befbb66c6f74c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/key.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/key.svg,556,76350471fbf43313d904ae1d0813a0fe993325f8ed35db08b89d154ac44bccf8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/keyboard.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/keyboard.svg,438,022f4deb646e9340fe15108f9a0339672294feacc9c71ff18794dec8fa65a2dc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/keyframe-filled.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/keyframe-filled.svg,343,107a9262f942468b8e44b40da5aa2076e2977f36947d33aaab3769ea12877596
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/keyframe.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/keyframe.svg,434,39dcd88a11d930893bc2d5dc7363306a2b0332b3f55a89331a9f147c347a0683
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/keyframes.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/keyframes.svg,569,6aca0a4933457b6f80d4ddc24f506a535202006c5ff118ad8cb9b871d7bfe946
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/language.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/language.svg,376,d2f3ac4bf6ebca2c9a6773c0cbc0af19689e172f397490931743a0b6fcf58d32
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layers-intersect.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layers-intersect.svg,359,e3dae7b20969842b4581148b16cea175eb29f496fc24dace6d881987ddccd629
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layers-linked.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layers-linked.svg,372,037fe29f1cda4d2d10e514f009c8ed6a273b511b20022e025336d9244fe9d427
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layers-subtract.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layers-subtract.svg,344,598ba1c7f9ce9fab29611700a69d02d4adf50471c10d2f2a6709f0f2643cede2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layers.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layers.svg,271,514fbbc69b8f378c6fb36dc801be8719a0c78dbb227460d91552b65346d71266
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-bottom.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-bottom.svg,292,24427da6df1329688f432b2cb3b88371b2d2c55abb27219b2842b6e5233000e2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-center.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-center.svg,314,a1c39e2a7be66fa2a6acaeb0b8986edb072cd5be1d5438c488ea9554efb1f1ef
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-left.svg,292,a5f854944e6413180f3c2c14a0076b11915e51e883539884b8062c596aef94c0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-middle.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-middle.svg,313,41b73319be4d5cd8c690167ce70713cb296574c1832e5a94356fe9d4244f67d3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-right.svg,293,516022b22ff5785372a07c75338e4cb8f5d995f13638998608c1520fcba4f782
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-top.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-align-top.svg,292,a5f497722c64174ce26450f78b6ac4a96137ef5862b6dd8cfd5b478101fe3c10
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-board.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-board.svg,332,520dfcea3c8c08e4c524cea49e0719da42d8262237cac97216ea863c1ea4fad5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-bottombar.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-bottombar.svg,296,d7d8977ee1e5a5d60fdc10280d2407dcae950fb13ab4d8fc2b8028090ed5764f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-columns.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-columns.svg,296,89b8fd7da313adbceb227459ae1b162faf1ad8f9c85906bf26b3c15283dce28a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-grid.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-grid.svg,538,1a171a0a0997d350ac41d8d38a4b89d2880d5ca67815e5a638003f0a5b0f831e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-sidebar-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-sidebar-right.svg,296,d3cbdd986acb595fe8eb6fda732d7d6abad966be4acfa9ed43b86ab3ecc03444
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/layout-sidebar.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/layout-sidebar.svg,295,96fc14226f19ea2d1015b360a2a9700ffb29259c28e0010b3609a666ebed414a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/letter-m.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/letter-m.svg,217,45b07cf01881426b59958900d1256905861528ecbc0963491695aad163e0efd5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/letter-s.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/letter-s.svg,267,62e9e79b7c601ca30e1b1cd8a59b78d172bbca79b71fac04b8d17ef1ebc49600
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/letter-t.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/letter-t.svg,225,ccd6d82cb0bb0b5ef699280f05b91adfbe3fd97f5a47f41ed3ec5e9473a63f9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/line-dashed.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/line-dashed.svg,241,dcc6a2895c729eda7a5d3f100212ba2fd8c5bb940847411ff48c9ee89114f717
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/link-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/link-off.svg,391,3e9a68fe54820f415c02743cade3ab9f61fd4541698a1921261b0a96fb6ae4c7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/link.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/link.svg,359,c8d5f553443e778d09ab2848edd3f0c4d5d32c12c68b02ac4e35759d94925b4f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/list-details.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/list-details.svg,437,32a23a0933b2b2ebd9a5abbbabcd79f6278aa80e5ae521429fd3461da30ab65d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/list.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/list.svg,315,6396b242fd64b2a04b62663b04f2fd615e1b852cce70e9b371bd892f426591ab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/loader.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/loader.svg,213,38d5e49296810a6943c95205eee69ff49fe32d12e1049c13047ff1a6875503e4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/lock-open.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/lock-open.svg,354,459121bcb2b7761293a4d025ebe62262dc317f4963cff9fe6c1bf84be54cca7c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/lock.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/lock.svg,354,8c0e6072ca6b84bf2c95313b2050781b12d049ae028d2a3219fdc8488793da1e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/logout.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/logout.svg,322,91e1e6146b9639e7bd587d820b9852c599b168a60f88ad5853be7e7ae800a34f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/magnet-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/magnet-off.svg,445,2fdae378f37e59b2fbb60526fb217d061b8bf534e5f782d6baf7a1cc089cbec1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/magnet.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/magnet.svg,342,427cada426c467d81a07e5df5f4313c69c3c102f225eddfe773d74dbf45146ca
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/map-pin.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/map-pin.svg,319,791c038701a7373fb2d57b5718428b5cafd8870e0c1775f640910c6cb0f318d4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/marquee.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/marquee.svg,319,51d6467284ff6404fc86617d996b0562027a8d7611e331ebcb7023336ba8c860
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/mask.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/mask.svg,320,ee3a5aa329fc7c1cf6c018831bc5f235f53269f2450511e2877aca29d58b9fdb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/masks-theater.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/masks-theater.svg,641,91bcf2bd8cace47542639de0c818f934a4205d6f7a6a111b83c96a26aea11933
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/maximize.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/maximize.svg,326,8c20d8913f7867736b2d70d3d1060d340f71ed8d591d3ca416d897f50083e27c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/menu.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/menu.svg,247,517e4ea5ff04ad190b05bbc2f135282f99c7ab9a4825539ae760d496811aabf6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/message-circle.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/message-circle.svg,368,7c59e47a510c027b0132041cde3fc28677cd411701ff8091b4260dda41f03e64
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/message.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/message.svg,318,e99871da4520bce1833f35bf3c568caea17d6512bcf2a27bbc7a63e8276452fe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/microphone-2.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/microphone-2.svg,305,2e0eecf66a3640355b351caf9efc9b385d30314f189f05c6e8ebd329d26891ce
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/microphone.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/microphone.svg,340,e81ea0c22740b9cc339b57a95993bdd88aa0122a5ea8000a27bed24779b728db
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/minimize.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/minimize.svg,326,0876caa7ac28c7337d09eeb5124d1d17c0d55ceeb1fc2633280d7be8c352f6d7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/minus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/minus.svg,204,e826a0c749e582ef4a2ed592f8027cf453b8005b08a6016cfcce701ea7c814e5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/moon.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/moon.svg,278,f2433ada10bc2969019f70a44caa2472ca1f5306909582fa0f57876b544fe1b1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/movie.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/movie.svg,423,1c9d401ed3b30cc54f0298a650863757bd78f07068fd88c068c7d3a90f935fc7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/music-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/music-plus.svg,313,c544d619f2a3debce972e68b52cc340578c3abf9cc85cc737edcb1e58d469720
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/music.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/music.svg,321,7dffa41cb26bfd15bc26efde378eea4b8bd19a022397ad93d17a9a32fd716b8c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/package.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/package.svg,336,5ef80b36633e58a5746d6f8162fc5d1699f4bb0a4f08ce41be098263f2fac309
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/palette.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/palette.svg,499,d338be1eeefc69421e0af3de4c408b03741f9580ee854e8d529b0d20ed25ec3f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/pause.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/pause.svg,281,81fb68e1afcf5a0a5a1aa711b9d911f6efd6fdcb658f548912b95a3ebb483153
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/pencil-minus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/pencil-minus.svg,294,19c0d505361bd3e998bcd9392e0e07b969b5659a1f91b7dc775d0ff117fbac3f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/pencil.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/pencil.svg,274,f0495eef1c47ab6125a094814b16091d26b765ca8e783f6ee80be5161c4b4264
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/photo-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/photo-off.svg,472,52fb268ae298c3bd8ce6715f9e7308fc495709163427c091ffd205300b6267a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/photo-video.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/photo-video.svg,468,01d86669c63feb5cccc83514bde670fe7772a57348b0dc360924bc9125f7f5d0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/photo.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/photo.svg,400,13bd85d34ae134450cc562564e9b814daee6a53ae6815abb8d53c98fbf3e7307
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/pin.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/pin.svg,300,a5f63c464b8c53808e7eb512740d383a42027483047fad1fd5c2d07b8f8c8e51
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/play.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/play.svg,197,19552340fbe4580b79d2733aa5665212dacd883bea9284ff993b34b08cade4f8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/player-eject.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/player-eject.svg,304,397ef0b4eeb6a654809b1831586a64035d1dcdef44a8181953667bd391862ee4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/player-pause.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/player-pause.svg,363,6367c30f392f64258e134b08949043ee5ae33d4e36c5b455c2e6300c7d5f60ea
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/player-play.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/player-play.svg,214,4adf81bf5d7d46afc99652203543692f16f642af06ae997ab79be0c376169cc2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/plug-connected.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/plug-connected.svg,411,914727268dea19b625fbf44b711cf50a93ab413c09503233a59417d56fb8881e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/plug.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/plug.svg,348,ae59b42b60c0254decd94d0e74c9dd214fe702903f336b35f0610e106e36dfd7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/plus.svg,226,182e449044de50607d8560c7633d3aac0cfa400da83676b75fff189dabe00a52
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/pointer.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/pointer.svg,403,539befd8ac1368048ff6f4c318cb41dfe54a48c591e702fa71702f8b018e55b3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/polygon.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/polygon.svg,474,4a7f566098f76cc9d7596f335a74ff70a455272394ab9675c2a07d082989e837
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/power.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/power.svg,240,17f3a5876b643ca1779cba7259ecbebbcf4e48f468ac167a9c08a4dfb30ab77f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/record.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/record.svg,230,6e7a918be1616171ab3426773e03782dd2bd5e735a96a8687c46314edb19b6fb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rectangle-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rectangle-vertical.svg,274,49637f757eaf12e4876f52dd4a073d50fad33b3e7a0d819b6b549c9ec552c576
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rectangle.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rectangle.svg,272,9d2f1a5255f56087a544dae7e7968e16fb0d8600ec8bc56bb862a14f654ea4aa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/redo.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/redo.svg,249,0c365fc89aa440d70f8bbd63fc7ba6f200275bef7ac340ce00642762c7182e78
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/refresh.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/refresh.svg,283,87bf7dd73258e16c9d3cdd7688fcd2b3d5b1815d8074e7b4c73cf005fc11ebea
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/reload.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/reload.svg,287,7c55265db67a32154e3153506a2afb731268428bce2b9d5abad33ce92a933345
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/repeat.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/repeat.svg,289,d006bbaef3d9d623aa8e569c4c231d47d1c4be33d9d57beaf8497dcfa79d8e6f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/replace.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/replace.svg,464,e01f87e52d52334ee3c00b06cd124a41d3976d09b9b27ee988ddfb532d1c2792
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/restore.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/restore.svg,294,ed6d38778b8743d34ca4f94e848472f91685792de391c1bb84824416eda2ea0f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rewind-backward.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rewind-backward.svg,244,c7f7f4cb8e6e5c1e9e29ce1008752e2aa9dd1c93a01bf2218bd7449b29bcfb63
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rewind-forward.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rewind-forward.svg,243,47cd2be3112d965bec40b45e5576bc7888b289d447d8da7571f82048fc3492b9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/robot.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/robot.svg,433,0c9d2fcf61bc2c0df7564205d98884a71cd86f98a2dd51ac45c6a55f8ae2a641
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rocket.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rocket.svg,382,3b54655ac640ddb9c7de6f0bf9286c8f165824ca3a67f048167df77abf9694f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rotate-clockwise.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rotate-clockwise.svg,228,7c520fdc59ebca264fc646e313a5acac395d450489398005fa9e93baccdca625
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/rotate.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/rotate.svg,230,b88a10adf5542ded4ea31e86a4bdb29628bd13f47c32b3642f09dd88ed33c013
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/row-height.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/row-height.svg,332,5d75bc95c5a77018006f6d0da5d49b5d365894447a0cd0d179354898047fd171
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/row-insert-bottom.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/row-insert-bottom.svg,316,6572852ad36a6decc987d4a5439555597df1303dadc8f0b6f7b45328e679ec64
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/row-insert-top.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/row-insert-top.svg,312,78a4be831b4ef19a7fee49abbcef384d290b2bf7ed5caed1c84669edf7de0ebc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/save.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/save.svg,340,a9cd4ce0d965b9e02742b64a3a172841079ae4baa6a6e86e270882692de78fa8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/scan.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/scan.svg,346,8c46f5dcc3a7362e37940abb4f184a972e2d1dca1f70b2b62a1762d5dba58a1d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/scissors.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/scissors.svg,335,c85379325b93aeaa8d9bd3f9930c110b9a0f9ef9a9cbb81e7f820ee74ec7bf24
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/search.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/search.svg,254,46d790b3611c0cd790969e45a83afba458a600784a632c54b6adc02f988f7739
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/section.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/section.svg,485,1fbeff018e6485815094c22a2f3be82804178bbe2dee20c7d5a6df5307c34ca6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/select-all.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/select-all.svg,608,982c5c46ade5f9895cf97fbbf29657e2fbf4cc6b5ec0ce56f63ff06a13be8def
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/selector.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/selector.svg,236,54c398aa36ef244123739944623846f7ede5f3219613322b886b085cd741f8bb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/send.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/send.svg,294,66900062faf164b07911b2e770797ce5d3a0aa54717585a56531590cc142b5b0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/separator-vertical.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/separator-vertical.svg,258,caf61d51c86821824b57ece7f2fb0c1a11a27653a3e287da74fbabc46918f617
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/server.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/server.svg,406,e241dfda0ef3a7eeab02279a20737b57201130442623074f0e8e101caae85c03
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/settings.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/settings.svg,762,2f45729e90e1bd1c5067297fc4ed2c7bd125b8f3db72f82fb705a772d8db755a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/shape.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/shape.svg,452,f4a7a628369382b134cd6e5b5bd84b095bbcba0ac2d7e8e0311b44517ee30f98
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/shield-check.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/shield-check.svg,319,22a2ee0c2c08b419a0073be3045c1cbfce6181036a7d0f090a64bfff203510a2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/skip-back.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/skip-back.svg,309,142ae31917373d039a2a868f0ce56e54e8feda05780bb60b9db28a91d88570f6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/skip-forward.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/skip-forward.svg,301,ae6b66721dabe09ff3a9b04cccdb75f478f0b9be01ea577f47c7df4b94b9329a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/snowflake.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/snowflake.svg,671,768ee632325e2ca74c7b95bfb7f1798db145fb61aa49fff8384447a55360da8b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/sort-ascending.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/sort-ascending.svg,292,3b4237a58911cd94a4d0ad78332b1f8e4514ebed087040a381e8454064daee8d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/sort-descending.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/sort-descending.svg,293,daec9dfca2f54985c559b4f4db60375588b893b04a19ce28509a4122f03c4667
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/sort.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/sort.svg,253,7568138a0623fa94e0df3f9ae8241d0311817bf546eae7f3de7bde741319470f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/spacing-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/spacing-horizontal.svg,316,bbc54b6fd4f4f6a4624e68b75792f4c6d30a9d33fcc838bc2bbca3e8ee77f9a6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/speakerphone.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/speakerphone.svg,405,536e71d6484e7d200cc170a08d62b50ad414fd3307998258e8dfc63f0632f0b1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/sphere.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/sphere.svg,280,e1bc1053b1c9738a0e903e359549faf523e30268f07b09fa67dee31c679097f6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/square-rounded.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/square-rounded.svg,273,d5c55bbc41e8aea51be03b166d217bc52f23a3806954aacb07a5d4dac51912b2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/square.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/square.svg,272,dabaf312c85a8c2afd758ee9973f542256468604ae78b5ae0e404848723cc264
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/stack-2.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/stack-2.svg,271,514fbbc69b8f378c6fb36dc801be8719a0c78dbb227460d91552b65346d71266
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/stack.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/stack.svg,245,f9fd8262a43511ded5375be4339b70e02515b3e1bd78c4bf5c04c8b8b6aef749
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/star-filled.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/star-filled.svg,384,d7f339574ce6dc62f89438a2e2b695c24182e3dc212b38afb7f7c9cebe73731a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/star.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/star.svg,312,8dad9955bb6e9475ccf2878ebfa767feb4760832cfc32a7f0b67f7913cc59f15
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/step-back.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/step-back.svg,227,995f6ba7ca842a7d1fa224d84163d953ded74e60d74ad05bc706d882ddca76a1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/stop.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/stop.svg,194,82c497fefe1b3457e007cab4d0d44161fd6bdb75c2c8abfc9611d3752cfa2eb1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/subtitles.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/subtitles.svg,354,7faec256877328bf463a42ced38ef3e71b0d070c6f9928b95e59bf20662c1f21
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/sun.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/sun.svg,330,b6150f085b9edd59d68338552973c18c6927aa1eef24f2e4c1aa070bf9da2e48
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/switch-horizontal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/switch-horizontal.svg,277,21e7ee0365aa689ec537d8509a5b4ff9226b4e8c82194cd25816eaab9d301940
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tag.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tag.svg,403,65b8eae2e30e68d4d8b07b7da125740a07c627c601d1f240a32ff64020d5e819
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tags.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tags.svg,446,d04ac26a8c01caf0c013b9baeeda3f6b99bceaf797122e50ba9c72a149d1c9a3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/target.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/target.svg,325,4bf26b4a2ac73bab0d6c6478ad0653cd32eb999588de9a3629c0cf962753adf5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/temperature.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/temperature.svg,261,79c4fd889bd5c634103fe4c0fba1d2ab202c9c6e831efc703d17e3f75179eb7c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/template.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/template.svg,427,27a504b8f8f237f268a60d9518b274609f24ba81b24dfb1b0012a7c1108489e8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/terminal.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/terminal.svg,321,bf2c39fe19e087fb6dede0f8408111e2e63ea3f3397f7e08831ee2cdb45fba0b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/text.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/text.svg,225,ccd6d82cb0bb0b5ef699280f05b91adfbe3fd97f5a47f41ed3ec5e9473a63f9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/timeline-event.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/timeline-event.svg,373,4f27b58c393a5b38f7f2e62047041334485382afd2fc8c8277b705e714ec0f5e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/timeline.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/timeline.svg,397,a8a083837565d2d43850ed2c0d39baf2c8b19fdf4bfe03afcef3782e6686e7f0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/toggle-left.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/toggle-left.svg,310,e6414067a8f0d76f64fff32ab2b0be16d6668f5e379dcb8e8d2bc55b66167398
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-position.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-position.svg,240,11d450bfff398e02875405cb0bbb8b6b395e3881ce00379a82c1767117987b4d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-range.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-range.svg,226,69f9eb79ce232070ad70f7999dfbd0ca6559029c6ce3eb4298fb8fc4b997a707
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-ripple.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-ripple.svg,229,59822ddc2498c473081d70a20c6e2a48f754654fd301b0860b6084fbb6faf897
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-roll.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-roll.svg,229,73f5a139ca7e0275c4e7638ede3906c765b6c9324ba8d60bd27537607a80eee6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-slide.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-slide.svg,282,6061f3f44886532249ff90e67c57e87d4ca67c5d92cc47a9916180ac54194949
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-slip.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-slip.svg,246,7b3d616474b40a8207cc7bb7cd18020eef4b56786fa7c545b139df1f233cb619
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/tool-trim.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/tool-trim.svg,246,60ed525bd69fdac3c9b796802e5a57bd9eea9041df56d1f10d37b7122c0bea2b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/track-next.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/track-next.svg,335,d4cdcd24ebd72548c60860092e1cbbc8b1b81bc6c2f4aee27c9e0f6f97338d5d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/track-prev.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/track-prev.svg,349,06b4ee533aff95363073db43a2321849f8e31166ed3aa2a72b0acba696beb3ff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/track.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/track.svg,257,e557d6f435d61492946a044a7b686dedcd01dbafadca963446d53205ca590e9e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/transfer.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/transfer.svg,238,08d5481fb19e8344ad973fe2d1c918578d4953dceae9349440025504703ccf97
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/transition-right.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/transition-right.svg,332,45a0c3cd5296b7afbdcd8c1eee1628c741d39484d6fcfde51474dbb6dd5b089e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/transition.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/transition.svg,332,45a0c3cd5296b7afbdcd8c1eee1628c741d39484d6fcfde51474dbb6dd5b089e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/trash.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/trash.svg,357,f4615b9b1aaddb9c7beccd2ad9338741dd3085717841e1aaa6097cae7c94fa9d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/typography.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/typography.svg,312,f4e900bf225ffff3ec74d08549998d62edc0d23a0bb3ace08f8508b70cbd4700
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/underline.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/underline.svg,238,72470407f5bad34cdaf6467609a87a5fb63da538030fe8f0d1392e2ec6d7e219
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/undo.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/undo.svg,247,d2e065160c45158d2535cde237431c22c1ffcda9f41e53f7e3cd4f0de3ffbc65
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/unlink.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/unlink.svg,414,0bee3165fc3936d36dbb4a7252b7c9c99a1ef7c5e202ab13039ab85ba36334e2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/upload.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/upload.svg,283,2fd55241ae0dfc767417646513e5888a178cfe537f5bddd7293639abb1b7e968
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/user.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/user.svg,280,0edca9c45e0f0ebc49e6d171d863b824bda60974b34a57d72de941bd13d6626a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/users.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/users.svg,357,bac4c2378810bfc391c1c8d08ad524b01989a2c33e8a99f74c8a4b13109ecf27
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/vector-bezier.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/vector-bezier.svg,656,c7d182cd89e4e1cceccf48ac7d2de799ce118db6cc3005a3251ef5594a180848
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/vector-spline.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/vector-spline.svg,403,99059c8a0fb97fb70aa799109cd058503301d38c5fcc1efde40779185137b66c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/vector.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/vector.svg,624,3215dc26c504e4134c4802e3c1a8921c57d6d32ebe3a5a92f2b6960ecfc28f5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/video-plus.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/video-plus.svg,409,4e5c066eceb942ef43391d3885643f35c04768e7ac177ded2116cdc8315bc483
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/video.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/video.svg,367,16222e742c5922f9ad7d5530dc1abb6ffaaebd0796cb3c686fc0349a498376b7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/viewfinder.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/viewfinder.svg,342,2cb8ff49ebc857c8b0c68ed81184c05bcf2661a49828332c90475ef8d55dc5d2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/viewport-wide.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/viewport-wide.svg,387,2a488cacf6eb92e1f7df1e7c0fcd6904b2fa7c7b9913365f58f7166ee97c3457
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/volume-4.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/volume-4.svg,301,cf314dd57348eda8cd57e6299a66de24d9f1a98704f05fd2c06138e5070b99d6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/volume-low.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/volume-low.svg,330,635ddb4dda46ab789e4f6955377afe87dbb55325cb1a00d57da80e29ec011672
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/volume-mute.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/volume-mute.svg,331,9aad8f53344e53ca2ef73aa7f923b298a1e563dd7fddae9ab4a3d778fdac3998
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/volume-off.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/volume-off.svg,497,a21fe30dd571a9f7b4d01baaf1d54cfc97764ce68c1955c8d7266e23de75b558
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/volume.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/volume.svg,364,094d7f2d0249b8d5c44d7f3d840507de44b6cb23d76ae5bf586babf672776a78
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/wand.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/wand.svg,398,4fa834f8c2b7576b6b78ea5896d8a03862b884e389572528d3db0ba6938d1302
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/warning.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/warning.svg,371,34aaad6a3ec62e6335d7e5e08ad3c409db6d7ef720ecf4ecff381eb761f81623
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/wave-saw-tool.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/wave-saw-tool.svg,215,5796a4351f54a635f6cfa38899bec300651811f223b0598595c720377824804f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/wave.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/wave.svg,353,6d11dd39021e873a6090ee43ccf36ba8b3ccee5ac89c55abd450184fbbeeb38e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/waveform.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/waveform.svg,281,3972098c07318ece3e215c3f51a6cd29c2f96850b8581e1d7b9bb8e7ebddd5f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/win-close.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/win-close.svg,216,87b85bef22da2fd51aa609c6abcd220cdf75e0a0775484a5869efce01badb515
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/win-max.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/win-max.svg,209,b719f4c22714633853d7e09c79063e6aaef2acc5ed360dad2a0719adb16d9d21
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/win-min.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/win-min.svg,202,d2e059f2b0889b7dff7c4167d78db74629697edb13163baed51d0fbef9a3c1c4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/world.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/world.svg,349,aa37bee8705a28a37e8c31e1cbf853376179b9f9d93541e08118a6bfba5812af
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/writing.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/writing.svg,329,410a1fbea25a83ec1e3e64a7e6ee5c2ab71b3453f928f6195c453ac1fa4498d4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/x.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/x.svg,228,7ddb8810ba5c46348fa4803f20f8a07bf1b568acbae7499817f2c3c055e1bfb2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/zoom-in-area.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/zoom-in-area.svg,444,713673edcd1bbc7f68808d195a76d003d77e682629e9811af1752dec568150e4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/zoom-in.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/zoom-in.svg,296,d4dbf2c782b127481c42be74c6fa959ee12c2aaf9370f6f6540ad2142ec9a538
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/zoom-out.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/zoom-out.svg,275,2f8783884af0401de5fdf68f8c9f52f04edcdd511aa3d308a3ccb5562c211042
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/zoom-reset.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/zoom-reset.svg,367,35a5bfe71e5e58df1dc0d8049365675cebfde9465012be93c69ef9c65050da17
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/icons/zoom-scan.svg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/icons/zoom-scan.svg,400,7567d5a8dbbd6f3ea3a11f1f6b99aff3ecf08e11f9e58c5121fc114d3e5d3c6d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/licenses/geist-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/licenses/geist-OFL.txt,4368,930853ee1daa68554d9e35c8a9175affb74f699fad9a5da6ee5ebe76379d9137
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/licenses/tabler-icons-MIT.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/licenses/tabler-icons-MIT.txt,1073,b740a1d46122672da62833e97f7e7c8a13fa85cbc7445b584b297cc00dde93db
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/shortcuts/finalcut.json,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/shortcuts/finalcut.json,1750,6b1628dbd4b162ecaf3d58d00e70c3d232043a1bc2990741e1ed9b60141dba68
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/shortcuts/premiere.json,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/shortcuts/premiere.json,1065,0a83b207ce0849dafd270d25e34c06b9ecd817a9105140a2902a31b61d00a898
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/shortcuts/resolve.json,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/shortcuts/resolve.json,1726,36e89fb54257a04a09be82adc009e70fdd0069dfc1ae44b0ea25d982c8c1ad00
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/assets/shortcuts/vouy.json,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/assets/shortcuts/vouy.json,6724,ecb75c072b9b8b6b75fbf2e640db1e56484a4ba2729659d3732cf27538b8cd73
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/scripts/add-icons.sh,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/scripts/add-icons.sh,1134,895ba9fbf9e82c05ce0f87d10ab63fee9f6590ec959c350f633bb3eff24d1c51
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/agents.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/agents.rs,1945,315af723c868c5643c7a996a21c45fa89bb1ab78001b3f440a829844c30ccf33
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ai_state.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ai_state.rs,80586,7b12b67020c61f6f54263f981865d0a0b60a0566ad57c80623125c00ec0c7a55
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/asks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/asks.rs,15897,0d31572f089a13f2955a5f0e60ce60b693e1263e0a444246aee066aa2cbd36c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/assets.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/assets.rs,1879,4dc47d44889ef022373eb0dc37a067ece94acb03e26056c43b000ed47c57ca23
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/commands.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/commands.rs,58370,5c9173444646e8afe32c82d53514c793e376d62da391a2dfe3a64c573b925de2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/cover.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/cover.rs,4310,2dd40b0a1b009eedfb5c2fd3cc38837b51b1ea451f3b5100e0ca927b0a946bbe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/draw.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/draw.rs,2295,7bd8bd11df2478781532ff28345829351339000e1328cdf50d26189d300ca75a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/edits.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/edits.rs,70619,576a7643a9edbe017f2452ccfcec312d8da6a1e0c80acec938d500783f4cfa8b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/file_dialog.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/file_dialog.rs,19613,e191f0d99f15eba2d16a173c93de3edb8c837c560d49c31f6ad5a92bbde9b366
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/files.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/files.rs,21921,4c5c9c902efed9fefefe7f0449a05c2186463a4032f488267e79b7b3e341f7ee
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/forms.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/forms.rs,9872,6a2d8432842d7808e11724564381322f311d48a0d321015ee9126bc3d029ab68
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/hand.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/hand.rs,4310,dd836b3119f328dcc00f4aa7a6b8db33c5ecd8129b5e633fadb03f085e211c21
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/keymap.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/keymap.rs,25915,46800565401441a59f2f254df458a0165a0325ee7824c82c6921681edc08d3cc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/kit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/kit.rs,1449,13210ebeac90fdc6cc2967a0b9b462cf859922f924f2e1d7ce01e30fb47e2f20
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/layout.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/layout.rs,9879,c0e45634409eab1f13973328b51c3a929e499baf6433694a610848fb01a54bbf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/lib.rs,1410,16c16435f31cef4dcd55bd4f3493f8923a64b7e75a1dcaff2a2a2b5520d5f2f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/names.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/names.rs,6886,4c63d970a3e041fa597ab8b67cfd7d9071ad7173f8509b7ab82376cc46913507
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/not_used.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/not_used.rs,3525,737bb8e31e140ee45250e3b740c6c21e23a346b8e75965f69f9af25b9b520b65
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/pictures.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/pictures.rs,7165,cd45a3fee87b168bd5c8e956be69dcc13fd7ed08aeb6b668f39c4e43f1a53122
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/placing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/placing.rs,1724,d99b1194a2131f1f9c4f5aca4d7d23168e35149b4be183f5096c508b6bd6734d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/popovers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/popovers.rs,9811,a4b450fe499e332f34e73bf584d388f2bfdb9455b693e5f7fb11201b86f5df0e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/prefs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/prefs.rs,8849,57fc1676c75547aa78305b4b6c4e51ada358b885709efb9ef916b8ed1752ace8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/presets.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/presets.rs,2376,1f3058ab85da6f156f83d07c39f786c6b2d2073da7cb1588746fb1313287d113
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/registry.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/registry.rs,25215,f10b8ff84ccf8309c0794f741cc640835158605c710588c80e91e55f82871286
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/rows.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/rows.rs,3355,35a44934c1e18f6b3caa82924d2c10229b9501bafffaa4df534e01a34db0fdd3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/script.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/script.rs,3232,26f95030baee4641317a99bf5a45907cdc7812033851198694366a7e59e4b024
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/shelf.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/shelf.rs,22557,a28bb00d784d44d45a60e439f97b35f27062ec892e391848f88aa042a5d73c0b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/stage.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/stage.rs,4577,eb0f7633cb16cce60837c45c38e4ff5077ad12c46e1444e4b218ed8594e36ddc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/state.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/state.rs,76527,407de4453a1ff851d75e8100cda354440f4e158577d64838bffaf56acbb746e6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/stills.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/stills.rs,7516,e5eaf7b9d921f91e26a61737690947dc55c8ff7d3f54d98e4c431babf3da8ec2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/stretch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/stretch.rs,1764,4ebeb4de68e7708d4eb4faebd015f08c241d9d0b91a0a2d85a8966c0659d14ff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/theme.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/theme.rs,54405,2eefbf5cd7c50073f7304736280129a691ddb9490686d058c3b1201fe4efa47e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/tool_call.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/tool_call.rs,3012,83213cce8e36cc441c5959ed46e2f5d1c97f3f5c1d0a30728b619fbc1bc41725
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/trial.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/trial.rs,15406,e754e24fda6be1e4ff00732e67979352e20aafd1b74f111b54db57e30c1713fb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/trimming.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/trimming.rs,9635,bc4744e1891565250c5511915749ef801f111e05ceccceb05b164ce1d28981c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/arrows.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/arrows.rs,1529,14010aa926fe91067870e25a16c2ef01da4fabc38dd59ee9597ff24a741d0f9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/button.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/button.rs,17670,fcb4c440da9d01923ac7cc765029d75704541e60b40a555feb3d822e489a2c72
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/color.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/color.rs,16578,5daa8547257891fee25eb2fdf6c3294141e909629b2d3b46c17e009bda8daed0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/curve.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/curve.rs,16281,b396fed20d86b36c2c6f2e98caa83733a3684d22099b83e3a4b36fbec1669309
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/empty.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/empty.rs,6083,4a24994876148e1ff89ba78237f7cc9bde31a8266bfbf0a56a5e86e712f483c7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/field.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/field.rs,5957,9881a1d1de89c30b100d9f54b5eef18c3b2be03fb81644a45d2162856c1bdc31
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/gallery.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/gallery.rs,33346,bf79d2f7a48ef28c1a91a462f3447eee876beb546738ba9a033dd3c5d345cc48
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/ids.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/ids.rs,5988,7229fcfec00444e4b19745ee41b7f959a535cae174afeecf8d2a09f74ccd998b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/list.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/list.rs,4195,783acf763520beda14d496d509562610d421c518f2f79be4bb919a68699af289
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/menu.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/menu.rs,24167,cbcfd1b7d8c0f52f6e23c2f48ac125a0d7cddc8fcccf4544efc01c9dcc121214
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/meter.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/meter.rs,13275,c536b88337c171f9b894adeb028d7d29bca1ec6f7e12cf5e04d1868ca2e140a8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/mod.rs,19353,8406e18e314d8c5df59257a6d8829b6e2ad95d9586cdf886d68773572bc62203
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/number.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/number.rs,43281,ea20edf329fafbe915d834aaf531840af2b0ccd617c5559076f4f3e2f15bdca4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/overlay.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/overlay.rs,23342,26d4b9dbc9a73f8cffa93f4ad2e5e9c861ef2ca3b8770c7d5c0e19ca9728690f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/picture.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/picture.rs,5436,84ad8db330ab456b75e003fe43692722571bcc7ddf0a8ae311638e8314aedab9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/pointer.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/pointer.rs,7005,7b7d14a4589f7ec6c23f8f8ed1e43fde77933d68f9998a7e31fb9e4c3bb0dfee
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/row.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/row.rs,27575,6df58973366a97b90d7b5da4e0fd2043e9f67e83da988f9684d7f85f931a3382
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/scroll.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/scroll.rs,16467,8df040c24be6d0efbd6924822af2d93f3042576f4314d8afa79a16e818168671
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/select.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/select.rs,14520,8dae9eb2e09f4095e47c47231ddbaef7d146139d4b5c24220555d7ff9618c7ca
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/side_tabs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/side_tabs.rs,6457,8d0d6076e678d89748f07f5affef75666ee351839a5fc377a3ff451a4cc7cd3f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/slider.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/slider.rs,14255,c3a4527a053cbc19a0c7425e2541605c55dd1412aaf2f951bfec8910804ee3ce
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/split.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/split.rs,3575,789fb0ff5d8763a6302d886d3121a4182331aa9f706f226e58e773c052500846
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/tabs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/tabs.rs,11608,e3d33096fac8caecdd2deef55909c602a25e321f762e6ef42fde5f6dd4e4c5ee
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/text_input.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/text_input.rs,47018,ce1907fc5301c8f87478374179dbb19ba763751fac74c4bc1deafa2f239b9ad6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/tip.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/tip.rs,7301,7b0994aaf329fb865ace3c6cd94d11c8f9503ab94d2f9bd3c4b7eda5cdef77cf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/tool_head.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/tool_head.rs,4264,2bc36faa022de258b77b07bad8cd0d83a1ed59e189e32b65d9515624762a3a24
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/ui/wheel.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/ui/wheel.rs,9300,fa6bbf869d8f3363835ebdfe5f7ba322c38367950d9252897b84cca0701c6faf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/waves.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/waves.rs,14513,cc1f78961615e9af3d4c7c1ba015b641ad3ecbb93cf7f9daf5880be7405fd65d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-base/src/window.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-base/src/window.rs,7603,8bf794c7aefe933dcda907da03df76d4ead16a7564aed0595093503a55162862
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/Cargo.toml,383,2091fd8324a916fcd1a21cb342b9665b108e5d05954f58518fef080e45b8f766
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/bottom.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/bottom.rs,4843,556e41ae248e1e4ef20a998f9ff1379e97ab160c013fc4aba72865542ea4e7ab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/field.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/field.rs,24918,94b63294360a336ea33fc74bef34dd72f6f051379d9b21d4229790b4d5161540
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/find.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/find.rs,33922,3d90ec3b99292bfe1a7356c05a47f8c401b64a275f7040e6426801dd225864dd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/level.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/level.rs,10285,68238e44a33c858da449a50ef0850ee65e3ec49d018f9db6435d2b31b91f524f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/lib.rs,570,02339973c0a4d8c6a135fdd75b4192aa3f075ceb86e0c6e7e4b4bad39b3acef9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/made.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/made.rs,9463,5e2b0c4e2135bfe437ff8bc1561c70e49f0b507794b7cf973dd4523361180b90
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/read.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/read.rs,12293,87f5cf8aa12d4fcc7dadb789353c8fb8e5bf4765fdc3b2b92b88c64dbcf66222
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-bottom/src/words.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-bottom/src/words.rs,41156,f7f9ff25fd4f3786931867949f53281e7db6f3a3d9021d36f4b49effb1fcfa61
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/Cargo.toml,375,a534a0a4244896e2c6f8b3849b0f4a3a2ee17db3b087316c8b8b15c2bc30a9b0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/cuts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/cuts.rs,23489,8b00d356738537bc905d2dcbd6955849ec9e670ff3f9d1453d734241c228a9ed
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/lib.rs,669,56e9f59c42eafd3f374b845d290270193867870dfce83666a60bb54dec8fde86
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/make.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/make.rs,20091,fc1c7aa4f89adce3a5337ed6a6c0e822f8acf41787165aa164727f222ce9dfba
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/run.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/run.rs,13487,474287e9472a50e517ca8420c24933d8b0828c193f60339b8349ce70e5c6f23f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/side.rs,7830,07dbc60082deb49cef6ea963b98c406485426130c4affa714353ba523747e9f7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/tool.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/tool.rs,10759,d7bc1df0f2faee7b11c03a2e9a8350c470550c38bf1c4fda7fc4c5ae580abccc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-cameras/src/wall.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-cameras/src/wall.rs,13526,de17a0403936fda1443dcc33a303e2f9eca2e76803d71779d1372ba1441dd850
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/Cargo.toml,452,225a318edb2d89aaeb4f171fc6485006d2731d5ed5c29fc4d280edcda7f278a3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/compare.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/compare.rs,16874,a03c6f8cd00caecd9244b9ed96f15a48761da1a11ca079c4bb5075df8fb5814e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/grade.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/grade.rs,16670,996918cd0be59b198ef65fb040d8b4a86a020590a5b0feb6c50e054bff7ba91e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/graph.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/graph.rs,17610,5fc2906a969e15138f5601e7b45ff02557050c1bc88b039f4ea6dbe501889acf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/key.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/key.rs,11054,943a02482c416f26579a0a64f00f9226ecbefa3ef071d715f9238aae5215acc9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/matching.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/matching.rs,6022,cdb9c10d69017791bb59bafb58f5ce916a738bfb12f600e69c4698b35a95284a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/mod.rs,11820,16e5ffade5ad3b6846bcae0d996f71f9bb402ebc2c15edae0763c6c442f9e7a9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/near.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/near.rs,21678,6f79931e355cf48b0179ae5468674f0d167314f87b12df7407d4bcdface2eb38
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/rows.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/rows.rs,8531,860b9331e1089d7054cb48eabf40a8f7e5181dc0eeb825e0742728d628e9f6af
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/stills.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/stills.rs,10546,b2b18909b35caeef57d82449c8cc3569b937fb5ae1e695dc136f6183d8d86edc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/colour/tool.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/colour/tool.rs,39240,f9f25fbf365bc215b27341332787027439c7901761262044659e0fc7c43ac04f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/lib.rs,882,0efb2a9e69b643182d5270bad44ef6efe7d9c7ee6cd8a35b898157b08d5b63bc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/looks/gallery.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/looks/gallery.rs,35361,21f91834f57df49e0802a9171e0b20973efc64915d432e6ec2ccab274b66ae9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/looks/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/looks/mod.rs,995,a7cdca77a166629f908d5fe6efb503f96743d67526e0dd0382e2afddd96ebfe4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/looks/store.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/looks/store.rs,21550,5bc6d3be6ffa15d3f9b4bfae6c6278c698276b34a16309d7af86c573e094180d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/scopes/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/scopes/mod.rs,24341,eec1ef886c5f1e5466ca622872f00643c8a1c34e62c716ab9219d1d70002c58d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-colour/src/scopes/trace.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-colour/src/scopes/trace.rs,15166,3ff2308aff5feeaca9746538adf3f9a756521b7f6d01a1faef2a95ba8408e3c2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/Cargo.toml,420,2b0ecdbeaaa7efc7b594f2adb2ae55a95f3b899fabf76e5b56b1d36534f0ea8c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/arrange.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/arrange.rs,16914,e8f82fa9d0db26d28cae1c503b5ea822326d0e1fd2bb0bff9d1bb9517af1f4a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/charts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/charts.rs,15863,577262663e444e3aa8a84521143834aa7510c79e88f7f5a24d00b23ac7b9a398
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/cards.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/cards.rs,10220,a4db519c889b0baa0043fa3a9e05b0ddf790139e44f39d5867420a2f806f556f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/commands.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/commands.rs,7130,f2d8d10fb7d2f9e448ea9cff0dda2aa8614ffa72b2dffc913bdeed4cdfd687e5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/facts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/facts.rs,34389,ad1fcece0f549fdd42d3ade14f84705d3f05c4a118a8285f52b2e6cb64ff6052
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/fonts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/fonts.rs,11062,10292c26330498111a3aa6a0dc8bf2666c11b28fae6d0160ce18690cb1837970
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/groups.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/groups.rs,4987,f45bc8abace8fb9b5fb12ee9d053aa752eaeabfddcd9250f5f5998c5c6eaf8be
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/inputs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/inputs.rs,5422,4d76dbffbad26af694e4c9e313468d3608fd4ddf5fda68cc3e9d5a08ee93a388
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/kinds.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/kinds.rs,9666,a29a9dae76e744c4dfa7b9db780eb0b346639c993d6c548b17229b1cf7cceb3d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/mod.rs,20601,90b8b82db91dfb45fa772bb2895b59caa218076e500e876501bb563295f57018
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/near.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/near.rs,2386,dc3b40608571725af4eb8859673e8d167aa4b16d3d17d12da111d0e2dbd27652
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/pad.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/pad.rs,240,38e88ca994b121b033f0d05e65f595a5fd23314808249c0acf9d511c4f72298e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/paste.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/paste.rs,22341,2c150d70968b3f02bdb1328a9b9c3136d57231624f2bf3db816cf59242b8af55
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/ramps.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/ramps.rs,7658,77b800b8a57f51caef2086350cb6ade1f1b0ea73e183b9fa33c188b86dbd19b7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/rows.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/rows.rs,39927,6098299342cdba47ddf500597c6071aeeffc2e38cdf53dba8e98f836d6e264fd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/settings.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/settings.rs,36842,211396feccab8e5501ee4012e1eb9fe6f17f8f4cc990a64e6738e632801e315e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/side.rs,22925,f3a6414d1979de7bb2a3a78fabddc3786d5f0432a8d58e29649d592b269b547b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/speed.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/speed.rs,22108,0613ad9c02477024d1a1c488798623e73db586f36143e22559961cbae4235254
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/spot.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/spot.rs,19652,e1b236736f4254d04052e3dfeea86050f0e01ee2b2c585cfc4b460e6d7c64c98
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/stack.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/stack.rs,36273,857017699d3b5ed60afc2ec0e8bec73688aacd9d059001f86438c5533fde9ac5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/inspector/time.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/inspector/time.rs,6793,d0f492a7968b9b31532649eea20586f6cdf3c0db1e9efe75a740545b0504b65d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-details/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-details/src/lib.rs,416,b376e2d2b4c0c47cf8539dbe6c172fe24492dc495b214bdceda7334e6792db16
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/Cargo.toml,386,a1ed7f45d65cdff4c804bde812c0aba79e4379d69e73bf6a6f53985bbecbb7bb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/lib.rs,711,85511ef57c452c64a09b3dba0867b1cccdd4c033b1693eea9d17a9baca2fe029
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/nodes/graph.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/nodes/graph.rs,33915,674ba9dbc59c46af07b8b406d2ea1fa83adb7ca817cf6639c0e52fd153a21626
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/nodes/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/nodes/mod.rs,52264,a083630ae39d081c6f7e73739312a0d73e1951828281bb76cda2f9722c0c6976
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/nodes/pictures.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/nodes/pictures.rs,5804,e4a4758282553cf3b9b0e583f9f1b67c25d10faea7dea8b546f672976019d5a1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/shows.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/shows.rs,9528,f627c69662ba34c3540362531aafc1d59bda17881b5753967699631ba914fb51
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/side.rs,9286,a87437ba3d553ad3aa812d676a81aa92d26e27b2d2d9db19de165311861573c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-effects/src/view.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-effects/src/view.rs,2917,b06f1d53cc099c8f17bca3498ae1fc7c7d4ece5b053d4c4d454404e8bb8381c3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/Cargo.toml,381,ae01e21844d223e80d5a629e13d0c69756d2a23d07ae93d4b0886b79d6c4be77
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/checks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/checks.rs,13669,aa1afb56e759588870c3b692f89333428ae698d7757d16f3573f451fc3114cb8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/file.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/file.rs,31695,92d4589fe89551b4abfb5ef52450e1369ffcd6f2230f13d99935cd86f69a6fb8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/formats.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/formats.rs,7088,71028c4d07a56d51be72bf1f69ef472e21a6a3c1b3e8cc5afc618e07f0be5856
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/mod.rs,22974,e1fa7f1b1d2a587cd5b1aadad7b8d05cd09a636daaf265391307c0f8f9d333bd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/other.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/other.rs,5772,6a6dd0fb0e7ea30930850831024aeff739df815e90953f22d7ab34d2f55ed657
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/plan.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/plan.rs,27518,cd5c66d2dd2899fa02bb326566e9823d1e377d4332a9cf4c988da7dd84a8fde2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/side.rs,2130,5dec334908f720e103d4953b809e422a77048350c69bd7e9e0e20db27399b6bc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/view.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/view.rs,9895,b81f3d49f947f523ce1473d0582c203354c98ad0f557e75df3ec66a756605266
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/export/written.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/export/written.rs,4882,a00c2d2e7661acef66a09a253235feebb9351580c4ef782e7b82fc4bb11f5ab7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/lib.rs,290,89f55661256b79a63cbaf9e691463076ba2e4150a57ad70221ec0c0e1ec493ff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/queue/line.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/queue/line.rs,25763,252f166faeb5fda6419ea308d50951df185b3bd41edcbea054010d78faef046e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-export/src/queue/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-export/src/queue/mod.rs,24715,f8169736cc4a12434071b317cae08a3a71c4132d99cc2f5ee6a9e2d94e1e0876
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/Cargo.toml,295,7c5f304c262d4624f5100cf23e2b20cddb4bef5a819c4b4411f74bddeb60a115
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/src/frame.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/src/frame.rs,12998,591ab7e26c5f97cdeadd611eba29ab9e8a562d0736576e742cb644d660703293
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/src/lib.rs,454,11a4b64fd5cbd192fe994c5d2e2034085e37850a71aad0ff95f07b9f64445a18
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/src/shell.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/src/shell.rs,17463,ea4fa0c82866b346fbc18cf526a65f446c82b41de3200bae57d5046fb59b635f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/src/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/src/side.rs,13391,311c164c2d25c577a9ac7ad63ca909f85d755023a0f6153a026d74fb74268738
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/src/sums.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/src/sums.rs,11893,66a0301bbd3836ec3268695e6e65edfa82b18846e23601ed1b3a18785bd738f6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-frame/src/top.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-frame/src/top.rs,20282,088dc77aa3cc2e2220a54696c389f04fded0016a8fd8727eb143be42eedd7aab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/Cargo.toml,517,17662d26e863718c3c01076fc50d5061b6cca53cdcbe37452ada164e0f73e1d5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/cards.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/cards.rs,6308,9046e7da44f006478be94c5901b67ee22861baecb89d461da85dc11e1e79ff07
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/effects/apply.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/effects/apply.rs,19100,f399f1a284cf416ce07856bc21b5686a0471d88eb92a7602726fabdc1be2c6f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/effects/library.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/effects/library.rs,13640,d05b0c510b7249b98535c6ca09ab5dbf68bb6d83f0bf1f2c437ddcc11bd05b05
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/effects/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/effects/mod.rs,28285,41504d8949dd28a6a70cf985439cc00bda566d09ff48189eccbf3e869ba65298
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/effects/previews.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/effects/previews.rs,20342,b098efb0a5586e0b1e5c501e5749f4e8cef44875edbc68d2dd11d9ba843f20d4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/effects/sample/lake.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/effects/sample/lake.jpg,42623,8baffe9c8e2c4e5ae82275f8e2347e06bb4beb23d66f7b9ee1dedb548e6d8180
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/effects/sample/street.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/effects/sample/street.jpg,33589,de0c0ab61f50828e911cefa173f21129dc201728b6d6762577e022b08c3d0799
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/footage/facts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/footage/facts.rs,10652,eafbcbc6033fa7f8196224570ee816af44953c1ae1031dabc348832859dfe7a7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/footage/list.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/footage/list.rs,8490,51759704958db01d8ff6422f4b64be715a41f1d808a32b3efd397d3344bafef8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/footage/menus.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/footage/menus.rs,12090,1ce9d171346926307ff892014bad359eb0ed971d5024b98cd02dc55a5f5af9bd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/footage/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/footage/mod.rs,44407,a586ace40894ce7fab6e03bc00e9aa724c2cbcbb106fdbf6015848c8dfcba0ae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/footage/moments.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/footage/moments.rs,8911,c2ee8531570981e5c8cdacd0c7ffd9b177a01a6987e22c43c4c01dff50e81a53
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/footage/still.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/footage/still.rs,3596,2433769ffd4c32e1dd0b89b58e0c5bd0f5c38b941af69378df3dfd818e39d830
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/lib.rs,967,0ccc56e2dd2a54cd86e78db9779e93e3975f0bf11284c665865ace3ebd50b2c7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/library/ears.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/library/ears.rs,10530,ee284b4b497afb2fe205cf11a26e2cec50d8cd1d5e29a3beda3f928b2ba5ebb4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/library/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/library/mod.rs,42045,6d3599cc7790b24f5fc77fc73d9e7769b2fa727c48e3895770db9e06e111e860
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/library/place.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/library/place.rs,25452,e4e5074cd5adfd4fe8ef1844db362fb128804dbbf7ea40fc59dd95ff83bf49a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/library/scenes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/library/scenes.rs,6453,45baa6991b2173138f2043c4fcf44cae19afa2b9412aeffd5e33561d2f848ea0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/library/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/library/side.rs,14010,dc5cba33f0a1956a14d0c82195f3b2bb6bead4e0ee50b2931af79ba245b9d2f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/library/things.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/library/things.rs,11140,aeb4d1726970efcdf60580b7839f75b4af55001b9b60c6c6a9ab44eed33f667a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-lists/src/stars.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-lists/src/stars.rs,1951,c04c59cf3117ef9ee9687ad58596b5e108af4db25fec64651a9d690ce621da8f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/Cargo.toml,384,68a53daa5a7aa82762c697e8c545ff970196eead6cec0c621c6a2ee8c1d6f5c0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/follow.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/follow.rs,13256,801f98d8b274ef1381febaaa5209da6ca46a567fddc99185c98e9c90b8d942a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/handles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/handles.rs,24325,2cf4e807562535767d0fb87757ea2d947cdcbde7a0f817a700b59147430255f5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/lib.rs,856,d9c5fc5933067bc30a6aa08627bc859261d07f200890007f945eb0e51a84a0eb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/masks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/masks.rs,15403,4583c32a0248f4cd1f597a14fbcde1ccdcfa21060effa3352742b026a11768b6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/shape.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/shape.rs,10014,6874ce37ff3523b445633fbbb5a65eaaf16922a159d5ab5507eb6a77f6b96767
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/side.rs,16157,7bc7a38175f0c35bce5155e0732af8fae943a83040ecc4cd0f140163e21c877f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-masks/src/view.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-masks/src/view.rs,29956,db1849fc619735d7524e97882aed7927ea857d67917efce75cbd8c874013f71a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/Cargo.toml,399,338fef2de5488f31af6e4b9baead6b4322676bf3411d426157b33f86ab0a5ab2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/curves.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/curves.rs,14474,08b47c8ca77764a4907db68876b3261ca93b45a900f775f9afc9e3ff0f39cbc8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/draw.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/draw.rs,39513,6581260c7f40abaa369818907b357b71e99b1c0530bba527efe0f5bf1ed32b50
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/ease.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/ease.rs,15146,b251a0a30002601c83bf4b8b4d256cb19da2de10d3895a43557f6123eb2758be
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/fields.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/fields.rs,16153,9a974e140239f9576828cc34301f1e8009aa8cd6e914071e33a5150e822afa50
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/follow.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/follow.rs,9048,bf5ecbea80831e19a7eff3cd4a57dd624e8a17989d5c68efa940d9dcce5d854c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/keys.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/keys.rs,33600,a6d1db84bd70b6f5bb749dba39482d7470d40cfd5bcfe873aaf1aeb3d10b091c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/list.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/list.rs,12621,0b84b234cb5bcff2d2cc7706537ef5427a40ea20546a1dfd4d47af7cf821e67c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/mod.rs,58477,faf2c7d621c66950b3d9b9dd31d23905382b1d6c0a4a0d8fe55028a1c10865ab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/path.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/path.rs,21825,ea3580a7ae4146c4f4016ef583a483ec2c175cdb1e5c4bf31af98f7f9cee8f63
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/side.rs,23441,73f485f2eb407e12ec1d24a7177d8cd00720771f8b93e8fd40b460d47356336e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/view.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/view.rs,11398,3e6a92e6bfe93f7391a95beec19cc6dd1674260e92df1af53c7b1c8eded3cd91
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/keyframes/work.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/keyframes/work.rs,7407,f52ef193c9dbb72c8698fc34f819ffc64f4b7657ed1117b7ea5c70b528f37afa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/layers/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/layers/mod.rs,17658,ac9f5d1f29d8d780defb98f6319708acba502f237b640bde9600b3aaad8ec3a5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/layers/stack.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/layers/stack.rs,7391,8e3614d22a7a3800da03e02565a1ef0d48a94affea270506337a191074e4055f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-motion/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-motion/src/lib.rs,741,32fd09a6b87ac896232e1895f1350f56f0d2985a5205a5ba2d6e7a81dc203a73
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/Cargo.toml,351,d44a18af8c3c01ed024f437527354287de4f2efd217743871f3790fd6dac9a17
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/dropper.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/dropper.rs,5788,1ead4ec6720d5909dbf551c8a2028a93393c4548ba403ec217742af7d314f803
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/grips.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/grips.rs,13263,04773942b64330242127eec7662b2bdce0df6e99bd7a3a6da5173fb34eba84ec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/inset.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/inset.rs,7389,cd0230d03b6bbadd0e6f96e27e4231a87de8f336e81b9d4ecc0ff911bc87fb8e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/lib.rs,686,2f67c16eae5ccd028c9d3414b28f976e9ac2be5126df7ce98cac4048e7304826
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/lines.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/lines.rs,7650,51f34bf73abf51970c606c11ddfd326d92318bf95200df0e07810dc89faa640b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/monitor.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/monitor.rs,31223,a19453c61e339239c424ee6e2878fed2303530e84e244e10d5f99b1c402b8291
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/time_row.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/time_row.rs,15005,0aa72f3048ac9765a5ff0e48b1f7f32d0793a8232bf1860adbedc75cdd15526a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-picture/src/two.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-picture/src/two.rs,20629,61a3f6c433412793e844da852250d7d26137948da34cbe75312254c0175bb4c8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-settings/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-settings/Cargo.toml,342,3433f8d1ba9d1ac1ac3deced89b18c41886a871b7b914a68beed83b0ed2e3c95
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-settings/src/keys.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-settings/src/keys.rs,17186,020afa9237c3f108e500f261cfc6ee1cdb345054c040e053506eced89ca107b6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-settings/src/level.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-settings/src/level.rs,1876,0af8c996a2fb60b79ac142b381e37f2ca964e67c9b123a52bade47a019ef627a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-settings/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-settings/src/lib.rs,446,aefe7512f29da34ee0999646a44a632fd142a5d49cd86ddfc0db1337b55e09fa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-settings/src/settings.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-settings/src/settings.rs,24414,af4c721157cf3f81bd3cb0abb8616d32d338c7051905b1e06d3071009a15ef4b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/Cargo.toml,414,b6fe0498576d569ae405b04f2c5596076f33350a046200306b67d333c00297d1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/lib.rs,529,612fa6b29b1a9dbc4672c8bdecfa747b4d1c3c07e686673eaef5897b678d50a5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/automation.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/automation.rs,11385,d4bb07d3b05c2afacd30f3d2f7f24ba4df97f7cef435002d2b576e5e11e0b994
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/effect.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/effect.rs,33489,579e55732fd43cb3e172f3fbff5ab9546762cbedfd7177ae9de0a66e84a6b23c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/levels.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/levels.rs,3460,d65fa8764903f3ede06cf9c85796e431c434efbacd9496fcdb45d73d12fbdb0f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/loudness.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/loudness.rs,17832,35d62438c319154c3656bf621a023f7bb2845323d253e8ac303f97236db5bc42
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/mod.rs,3907,e4314b8d4096553820f746b8145f25a6cae5b7d35f569e812c1c2a7c6a540180
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/response.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/response.rs,10935,02c2a4f789a4888806a1f30820f6cad4e9a429393e51deb3de9ba42c9ad57bb9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/strip.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/strip.rs,10341,45fee765062683d8545aee08e99343ecda65fc495789c9f9a429efba915a0985
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/mixer/tape.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/mixer/tape.rs,10412,867a92e2e0784e27de0b3653eab18cc7ec3861adc941352f84f883869634597c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/side.rs,23056,33cba260ac2dad432a1d77ce6a7c592efeeb18c92a7fd4ffe34bccacc29d4c6c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/audition.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/audition.rs,9866,9ae6666d6eecdaa62a35f8925c0e02946c1600fb324a1eb58de11a9253360238
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/capture.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/capture.rs,9380,aaceaebddbbec52771f9caa40e3704c046974bb1ea321307dc3de7db87e39379
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/effects.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/effects.rs,10082,375b2f11e6b422aef1ea4cbd14653e74219cec164790e7da7c8d4f56c8452eae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/list.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/list.rs,21686,18c8f80e61a9aa5311abdd79dba3a86d262b47ef4d05735c9a9c7fad549288f9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/mix.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/mix.rs,24314,4cbe237cae195a3e850ec2e25c0fd96a2cba21a4e8244317cc6bba3272a3ad30
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/mod.rs,4396,9be3342cdf1ecb090f56a8e1275ff79b8b1334ece8209e6442bbe65a7c7aba30
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/music.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/music.rs,10484,ebce728acfe5a4f75056e359001c9f57d103107d048a3225b44c1fce59d52287
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/place.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/place.rs,11057,ee52cf2b6dd44672eb9a859c9c633729df98ef8642158375f2319d5afa49c683
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/read.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/read.rs,10527,057f9b6171138e77cab36fc8fa399c63c5f143f2a8d56ac42c08a9d941d74364
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/record.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/record.rs,31625,e3a8448a51c655cf76d3c1050ddaec7e137ebdf8bcee326279cb79405aebefa7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/review.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/review.rs,6789,ab65561dbd1c48f114b8c8bf7f3dcf322e006d46765ac7c31330c7e11eeb9a94
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/sound/speech.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/sound/speech.rs,19617,0023a222a5ba37fde742d4c4a4e8fb62dab17c7189e4b2d1e95dfc0c6ae44902
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/lanes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/lanes.rs,44239,e236dca9c140c53734018e6c165f85bf291e4910881014e5308ee48e3d409402
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/menus.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/menus.rs,5220,47e78340679deb3fcb5b761be3164a01bd8fcaa97c1b0bab3d81ea6bad609789
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/meters.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/meters.rs,14190,2088fb1da83f107004db266676b5081d9f4141ed694f6ace74b212ab57eb06bc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/mod.rs,10007,9e72771b10b9bf2b72f846a76fa366807fe0542203a2c81570e5361f4b45bfe8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/rows.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/rows.rs,17480,d598a0cbc4278b265fc7862a697a281bdefda5f045409082a51fdae15c66b3d0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/sums.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/sums.rs,16252,4d98776caf6134422e767c9a57aa583abc53e175567dc7c8b747fade7cc95ece
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-sound/src/tool/waves.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-sound/src/tool/waves.rs,3008,0df90a686fdf25381e78ab98767d3409a220f941c3ec98021f58663ec86f9222
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/Cargo.toml,369,3c18ddea893115c407e9314e6647aadf95904872a5cdc2022da33c1182aa8dd2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/beacon-street-sunset.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/beacon-street-sunset.jpg,178049,f0ddf952847a30d56fd7a8d590259a6dd0f1530322b3b66ba9cd241d9675492a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/blue-periwinkle.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/blue-periwinkle.jpg,112553,ef3a27bac6c81261b40d4b8649dd666954cb9fa06a97d3f13981c0a914790938
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/credits.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/credits.md,692,e3ad1f02fde3cd6d033224689f847290121ee1dfd93cee260c71c381a27f80d5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/extreme-desert-hike.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/extreme-desert-hike.jpg,49431,17b599f6de723f1d5b65cafa0c804f4faea9f8b625f0a73c9b593317fbad6333
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/high-trestle-trail.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/high-trestle-trail.jpg,104555,dba8ecf4f9e4082fd8fe6d9c0c3215e1f3f49c71839e5b27de30889345bd47f0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/lake-sherburne.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/lake-sherburne.jpg,223099,1cdb38917e5c454f88acca2e697f6345698926fd494f8a1dfad8f691fb8ae0ff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/music.mp3,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/music.mp3,736941,5beb0fbced04e0d8a30ab2dfd06751458eb8713ad76f4af8515c4fc05d094613
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/oakland-zoo-otters.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/oakland-zoo-otters.jpg,226873,7d3c5b5f1fca13a63fa68a07fea1db5c9e3e34c7aa830b3480a45857ff708486
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/pondering-heron.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/pondering-heron.jpg,150814,251cd7a153f63024dcbe7e22017a0b012409eda17b1f6d7ac42e5d60492163a6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/roman-colosseum.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/roman-colosseum.jpg,211777,21a203e020b45406e39c28c23ce37adeda849a412febc23bd5af8778a40a027c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/singaporean-cityscape.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/singaporean-cityscape.jpg,199909,c45a49628b9083bab49a4629a006bd00fbc62128bbe2514c04f6fa450f0944a1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/tea-gardens.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/tea-gardens.jpg,300523,3b0fec680e46ae00a183033b703dfc703963f8810fa7c7fc27bb108dc563acd7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/voice-1.mp3,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/voice-1.mp3,29421,8a4f4e2dc70aa4f2fb1bceca4e9d2de212f9fe7a8fc73653e9727aec79e0afb0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/voice-2.mp3,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/voice-2.mp3,28269,2662b41b4f8143c86d6b860e9d3c22f2703e97fc2fa6e58d8e54069e529c22e4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/voice-3.mp3,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/voice-3.mp3,33165,126bab8bfb46ca36c20975f64417702b5103941bef6e0b73f12478b3989f3547
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/voice-4.mp3,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/voice-4.mp3,36333,0f670fbcd95013c0deb62a386443b777a57957a5d538a7d2da9d6fd7ed22edb8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/one-day/voice-5.mp3,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/one-day/voice-5.mp3,27693,86bde51987724771ba77eba45d3baa43a0d57d476747db4a14e142a211a11bfc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/posters/numbers.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/posters/numbers.jpg,11649,02e534a0ce8a148ddb1068b73b4f5012e0bc52875c9762a5b4b6239c4e2bd81b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/posters/one-day.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/posters/one-day.jpg,13366,0a0ee9491f83db4d0aac29a4feb29cb658207682c76e8f0250bdaf4d3d3c9bfd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/posters/opening-titles.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/posters/opening-titles.jpg,12835,41fde0b1b68fde4842fff4fc2afc948145d840899b233d2cb37650bc6dd4f5c4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/assets/posters/vertical-story.jpg,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/assets/posters/vertical-story.jpg,5349,a02a155f9891196caf9126b1b043b057cbaebcbba8374cde87b28e61a9ba5a37
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/dashboard.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/dashboard.rs,25837,6b4f9f73c35bb66ba70767b0bd0bce0d21e96db4ea1f6cb233c3919c6099e18d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/first.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/first.rs,5447,6000fab5e4696812528e68db29134ee07444e503790ac2f05676faa73fa4ea69
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/lib.rs,786,2c0f49e68df2266782a4435caf0c895aacbed720ce0d48b4ff9ac42ac1fbf996
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/new_project.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/new_project.rs,6427,efb8e2fd4433819f57f67eb2fb2e7907abaa9ef9482c7ec70473c6a7d8b65dbd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/one_day.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/one_day.rs,9626,8cfdda773df26f8984fa5da36465ccfb35e8f2ae5a5439c29f7cd97e63c9f37a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/recipes.rs,18809,3aec7a16bb1affb971f27e9de72d494e5cf4dfe2919099e8c64dd8bd616323b9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-start/src/samples.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-start/src/samples.rs,7314,9095870a25b62ccae247638bd9684ba34819279ef3089378b1eed3b76d00e19d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/Cargo.toml,375,1d1fb3ac2059ef3edec5317c6849a1eac15c9403abfee0b3bc9aaa6b0c653d74
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/acts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/acts.rs,12040,a6997ebc797762608f4b8286d47b21927b595276164388276ab217e809bbd781
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/card.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/card.rs,10999,bbc3b8ab26872cf0e5e33dca36df3b6b4a037f8647e2646421e1274334754f58
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/cells.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/cells.rs,3402,56e707901847b79d0254c5f3bea33d19d232956dcc36a7586f2e83cb41a73cd7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/column.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/column.rs,16328,f22ddb9342304c4f14a90b397188a8270e34a6c8eabdd705b9bd5e7bbafee567
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/heavy.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/heavy.rs,3041,aaf67a31924bf6e2444beaa372a7179273298582087b97ae3c23669fab870628
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/lib.rs,941,dc06b3d2f5438d312e168e8c114b4a2d7f9740701edda7704d6845cd5f045929
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/map.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/map.rs,15158,b525d7568938d2719f57f8bdc662c79680852c5f901599fa34c8940725e28a3d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/moving.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/moving.rs,21761,75261767ed9a255e7d39438fd3afbb35a23fae3d409f92d66880eac14c9a4a19
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/paint.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/paint.rs,7460,a09b9a6383afaddb40c2eb7c7058a361a06503031cc8c246f0c4b2271c901b5d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/papers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/papers.rs,15464,6774a93ed8aa53ce0878bc5e0eef5f679b97a3f5b64675950c05696aa23b4457
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/planned.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/planned.rs,8563,90310def95a02dc36de6d3173866cb47168557243c5b1ee5390145c6c96fcaff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/scale.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/scale.rs,12348,43e58a26f4d6acc4041bfc50267cfd45792abbf575b8cc572908c40a3d6cf8e6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/source.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/source.rs,13058,9c30e0414da003a80043d1332b41e319a670267b0115386f81f9e8806a363333
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/strip.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/strip.rs,30137,63ee000baee3bd088407ffd637f29e55ad712ff6de3d7dad890b20138cecf694
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/treatment.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/treatment.rs,9505,0176fd50b02b04b73d9277c2943240a3fc2762505add2ee897e4432eaf41df33
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/typing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/typing.rs,10462,b6cab38adbc42e6b98141ab1870f853f7821fc1ee743850d4f1c22c0196e53e2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/whole_film/light.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/whole_film/light.rs,3578,f29e1fd9b6f12da45980353dd8cde9fd935a84e9b9ff09ce8ea7b2a9cccd0cd7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/whole_film/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/whole_film/mod.rs,27667,9045e5ef2180ddcb7af0a9d27cfa9318c314de30cf3b0f61f2a0d9d7377d0da1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-strip/src/whole_film/still.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-strip/src/whole_film/still.rs,15376,496ea35060e27ebc5f138471e3c87c68904c3a853c36a53d78c756bd76c19375
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/Cargo.toml,353,563970feecd25dc01ed6d6db44ef0c4dedd524cc7f2ebb7872882b9a0d95be7a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/lib.rs,207,ae7b2ce344d6e088e07ecd93bfbb49ecd37bd18afe907f18fe966f7b7495935d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/geometry.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/geometry.rs,30364,a06b7bd73973903ed0638b11836831a8f13505e55f83e9b8404d6a6f77b029ff
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/guests.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/guests.rs,2853,00b1643590388fef469fb4b9247d7fa50b9c8f52a23f6d6a0699dc866d9f4388
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/heads.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/heads.rs,21642,0ae1ef2376d3c87bb5d8303644abd99b59c894da72110d72a9b541d36ddc8eb9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/drag.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/drag.rs,24099,81b95253249b5291e8f55ef2ed74729fa2ff9f90effa0e5a94ab0af532e5a737
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/drops.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/drops.rs,24494,9f14d2951d5b8865a81298bcf2a3fc6df26678a1d9a6f57283d408ec14a6edf5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/hold.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/hold.rs,12763,1f9af1ae4db0fc86f92ccaa4cd3fccafac36294ad0597a1f7a3710a5ad4c48f9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/mod.rs,12641,609e2014b13c7248e6db1aaceae7ac3cab3f377ce11f5df3796b447bd4e3940b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/over.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/over.rs,12019,6f71209e8bc55b070f3c18a7a091e7bf75e4ddc53e80f3c48dd93b61688633fe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/pointer.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/pointer.rs,18309,98f7549cec21f0f54ce553711d2a2ad5582263ce72e72d52bdb9d4f6ace7eb7e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/told.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/told.rs,6439,10b0cc7e61a483be394fa06f238f474b95f131f488d4a08549760aed10a6a98f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/view.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/lanes/view.rs,14620,ac639f66dbe3611254a75b7d24b7e4b17e915471fa477331e0cf058a1435b65d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/marks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/marks.rs,25984,3edab4799311868c4c5e6e1a12f86537f8380a7e4ef8bb8cf3f1f6fa4348aaa6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/menus.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/menus.rs,16706,a56baf1024377c201856a3f60a381e3d0787cdb074248e3abf524f9450d5ba6d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/mod.rs,10240,b466e87439f423c13da9a9307f03928ea729a2fc3885c4afee7e6355ad385edc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/naming.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/naming.rs,5467,80e73149ce019a35cd1436bec00b74e9905bc3c91cbee546884fc609c0ecc548
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/clips.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/clips.rs,23290,e5b9817982adb777c28412d5d3b009799fe6e41b1ffb680694509963e007fe98
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/mod.rs,10088,c358763fd354205ccd3674e4974cb341cf511badff59410f65c74a232426d12a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/pen.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/pen.rs,4887,0319e565e12c9b99844791ee3ab3fad31e5287053e5b646ef70c05d915a529ab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/ruler.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/ruler.rs,3834,6bef4826129103f92e5032e4cffcb9789f76a3ac3d2a4e6fd42c47a6428e5491
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/waves.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/paint/waves.rs,13431,9fc25e3af9e35f38ad8606a6f3fe8e0ffd5002ad0a586b383404bc557c5c2ea0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/saved.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/saved.rs,3555,4e6e9902a4f4b2c537f996cfdefa774be749b7fa48a23b752b6d532ab027b942
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/shown.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/shown.rs,11670,b84caa8707ad7db1d0dd6b7463482edab0863b7a7b300c02196bd02f4332a290
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/snaps.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/snaps.rs,10488,57e5dbe8c2b229b9d59e8554d5c68f7c50b4ed078074dc8e57391b144718421d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/stack.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/stack.rs,30230,6ab920a8a97cafbcbe574b94670e1bfc44b88d2b49f6bb5587919406899c3400
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/step.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/step.rs,4559,73defc925a1a7a2600ce1ff78e5831ce9ee4060b7305f157e4cbff5a81b1b5dd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/swap.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/swap.rs,7352,dfb24adaaa05c8a6589d2e69cba2ab73931228f47597072cd99ccb39d60e3f14
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-timeline/src/timeline/tools.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-timeline/src/timeline/tools.rs,28206,ada10d08569bff35c80efe5c46bd473a69a57223651604f517d3d53b5482a3f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/Cargo.toml,374,1ac6034e2fed5465fde388e903b441bc76b6ecc710a4c3a284bd7e120c9ab6f0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/acts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/acts.rs,27647,c400c6533d105c487c3bd15a75c955ad1524b78a646ca97ef2f099f43445eca5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/clean.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/clean.rs,8129,27543cc98644854c765ee14dd3ae696727f8b9867dbcf399065b57924e47cd91
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/form.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/form.rs,12234,fb379f34da80c04d20a262051af6b4ff5438c937768b52b959ab7df86e1ff3fd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/make.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/make.rs,16166,b38a29e098d9b1ea3ad4265555a6ab7dfd2c481702d45f82d0044138efac3797
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/mod.rs,10588,da911b6f9e469d746e129d0fceb77ca3e3748cc6b2d38ce3531c04508de5049d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/notes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/notes.rs,13949,d06bfb8d067a3d2b56f345567f7ce8f1dd259f273a698205a9792730b8f966cd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/page.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/page.rs,53578,138b0c7f461a417016376598489f9ca4d461c6c6e271bfc261ba3aff42802874
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/publish.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/publish.rs,16184,64c052e8816e74452adbe40c455c9aa55af817f4a245b56b8b6a6869b865da59
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/sheet.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/sheet.rs,20375,b37ab25ebaa8cb32ad80ff3d192d58f2dd5084a45355b4339f932443f7e0fffe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/side.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/side.rs,13236,a21ba0777d89da5e75b07d54b1d83cac67306210f971d5688161a91fe6043360
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/style.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/style.rs,22705,7e3f17e3d92a43fda2b9204f63f23d2d910de7053d274546fb525541bf3239ec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/captions/text.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/captions/text.rs,11352,69652a6b4c7ab75197253162045353c5cdf5857b97935cbfb19ae9ca615535b8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desk-words/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desk-words/src/lib.rs,241,bca712f19537d9ae479302155874395096b44b25c1e81c96c2d1778f2e2510db
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/Cargo.toml,2891,bd3063772df1c1e84545f93f79987845469f3ae927c6a5873e378ae5d9bf900a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/demo.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/demo.rs,28939,3df3e777577f9e953a590e3defe237c91968bac35a94c602dfcb7a48ba72dfb7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/demo/borrowed.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/demo/borrowed.rs,27220,335ea5d4217798009231f99508c61cde709a562fd7fa716d880562ef683ed586
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/demo/eight.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/demo/eight.rs,19698,974db8ffcb05f7ea0654e3bd4a006b7e501fcfcf0cc0cd481580b0786f793833
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/demo/media.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/demo/media.rs,16028,810638c93f00c1f6f658a25e45e078c4b43ecc7d448e1f5457de6a903191a55b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/demo/small.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/demo/small.rs,18782,c581771062269f467338ce95fed93f4f76038d3f8bf0c81f785351717f91ce8d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/lib.rs,14966,85cb2c902ea8eb89eaa2b1dea40e10edf6fcf1637248a43090a9915a47b5a59e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/src/main.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/src/main.rs,62,a9290db3d7149bddb88a28d1d4f8c21f9c852ba10161fdc088c8efff89fb8a2a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/tests/design_rules.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/tests/design_rules.rs,14383,900436c22077213994207eb706d78761b93576f5c83916160a218ed04062470d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/tests/keys.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/tests/keys.rs,9162,1c8613e938c63fee3fc786b74cd37162120f16436e81fce50c7d2c1d11790377
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-desktop/tests/states.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-desktop/tests/states.rs,16821,00787deebde02aea002b09098efcfceeb9c1adca57abf12854390a622c712a38
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/Cargo.toml,666,f3dd5f0a5133a326042adca15225cf759a09c30d2bafb3c905fde8f8131d6737
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/cache.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/cache.rs,34550,f1ab557818d626dffaf08181904600ea6dc7369a56ac0bd0ec19e4f74c49fb35
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/cameras.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/cameras.rs,15221,0cc1570814d27ff1780971e379158394e5a5b25eb6579dfebdc9b1cf2daffd42
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/claims.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/claims.rs,9505,e6ede6db1699a7af345f77e98968b788caa97ff16c1b28a5de28a82fd95e0379
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/consents.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/consents.rs,14880,bcbd6f7c6485fa9820f2a998e637a4c44d7665e50f7dede08fd0f4b6e0d05b07
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/control.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/control.rs,24534,4632679dbf66725fe9b4b7cd66deae6788182b67ab27afbb251b372eb711c767
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/copies.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/copies.rs,2955,fa24b238c99b4bc21a969d2779fda767c68f41f3428710e4172f30e465fd8e9f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/export.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/export.rs,100496,f19e130319bf19ea801ae6a83a7741bd0bad3c908c4dd17eddc7cb55e84ce20f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/export/kept.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/export/kept.rs,9788,a69f2781061d93b40c94a9b8c0cdfa2f9dc466bd58ac93db66a55cb1c575db57
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/heard.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/heard.rs,12067,919c1ac707f0541661bd5f1384aaa598eb18795ff1dc4d0edfec606765b96d50
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/holders.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/holders.rs,5119,24c19d510ae02caef3aacc4e6e16e80952b1eb7cafa8096a2a44d095cde6e5cd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/jobs.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/jobs.rs,22190,1d84d85f263efa06f1b68160bf37eb85bb64481298875dcdadccb26169ccdef8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/lib.rs,1386,eb4a6825ef1461af6a9bf94fa15a5ab36a37c25585d336b334d9a9050d3f81a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/light.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/light.rs,39807,c4578135b0f6a9fceb8b79cc579b230db465b7112e224a776cd0d0afc93a3145
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/long.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/long.rs,11134,6e0b5c9fd0c2713f3644f9483641a365c127fad1fb98180a91c15ca0e61bfa9a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/media.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/media.rs,20771,1a9ce4e9d2b78d4453de600059557b9bd77c3ee4fdc21c6db7895b70db3dd72f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/missing.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/missing.rs,2157,a065b5ff5ed558e2fdd36d077753ee89d4c6ccb211c43bc0ccbc7e93c5dbebab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/moments.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/moments.rs,9994,ecd9ee35dc46f9658bf569148c2ea04963620c6975508c22bfb0ade729ea2e9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/parts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/parts.rs,7005,6e9ee2c37d04c9ceb0f198727247646a9217b6fed06d8e7fed72450fbaf402e7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/parts/plan.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/parts/plan.rs,36394,f82f37e2cead7e4d746a7ecb0031d0dffc441871cb9d4747d1829717b8749187
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/parts/sha.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/parts/sha.rs,4666,6193246d766126c3294bccef7544b7e7b5623190974f4124dcfb38d57a500bf6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/parts/store.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/parts/store.rs,12001,8a54157bb737d7d01308cfc55e5427e3f7270e7917afa71e227c8e5c144b61a4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/playback.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/playback.rs,34415,830352ad7c9a08da4259a7fa7eb7b010036ecefb65d43d3b24c837bb8f68e87b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/same.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/same.rs,3682,0302d1a1bfb9c0d03ffaadf48186b8dbf951d3db0536588a9739f9c73afb6690
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/scrub.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/scrub.rs,23180,097ad26a68900a07f3aa85cbc73f6802bea7c47d3656357d5d40a65732073c92
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/session.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/session.rs,84799,58495beaae3bf29bc068c758c59985c272984a1acfed232efba04d19e8819551
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/toolbox.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/toolbox.rs,10402,c19aa6f57434f7f4ed5e0ef9f2366f4a33fb14eb1a05c71a3efebb115fbc5ba1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/src/versions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/src/versions.rs,11606,8ede8d81025483dacee009b706faf60910ee635c9b67027b730f1a7702e436e2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/again.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/again.rs,9730,4ed71c911f7ae1efab4ea458ac00cbeae566f2e951422a75f3eb123ccc8e0c83
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/asked.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/asked.rs,9579,95113316c3634293272b76b31e732982a570307d2f97bdc0cc124c30c1213557
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/cameras.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/cameras.rs,4525,a18e68006895059417cfe407f0bebefff0910eb1df5d41df868ebdaaabc9b8ba
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/common/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/common/mod.rs,4836,b267ce86a637e919e4c523a08c2e5fdfd4402eccab2f2f25b462849fd32ad10f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/control.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/control.rs,19154,bf30512489212e5620e63bad1d0681d5a4a8b6841ce885335ee86d8c7ddd2896
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/heavy.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/heavy.rs,7140,c8ef5ba9c36e29d3a351e485171044242560c521702cc12319d29cf1a983eff0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/in_step.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/in_step.rs,17256,a5d6cf379639f7d632a1b30e455006ceff5d485e44c9d08561bb929ffcdfad9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/keep.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/keep.rs,11708,07f8a71ba657c045f2e7a0f57ce982abdae427ccfd1b15f88157ce2d1704e46d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/killed.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/killed.rs,6607,de9713685288c56a97e70f7945e574b62ba6ebe86cc8afad33bee3ffce808197
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/long.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/long.rs,6813,9c6d4548203a2e4f17f421e0bd52a819c3229413e5c57e6900f9f9d5bdcf471e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/moments.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/moments.rs,5174,8ca2b5f9a77fc5229e4e588a7cbfa64bb9f1ab26859eb403dae9cafcdae8f749
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/parts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/parts.rs,32641,ae3be4beef25931be26a5505e0cd95152c2970daaefc5a343dc7138df8db32b9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/peaks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/peaks.rs,5114,185c7b08cc86c7294bb9bec55d7c7e0567eda702abe96e8796ecc9894c9714f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/pictures.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/pictures.rs,9883,8dd638e5c4bbfc0feea6e8ea57bf94bd4a28cd8fcbadc8edb2571811c16c6126
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/real.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/real.rs,25747,7892e9f450493ef0cb5053897ff48eeea3308241d80e103d86a59d90357f1874
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/recordings.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/recordings.rs,4217,19437c34e1af50016878d992ea835cdbb55a7026397e16062763dbd84edf3ebb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/scrub.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/scrub.rs,28008,1865800c4cbacb417c06ff04e9384d4217a054e9e259d511888aa68c83a65c34
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-engine/tests/still.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-engine/tests/still.rs,9849,ef8ed4ba57db13171f80be9ac03ee02918fd6e7e7c678ddf1f51e96c77d2f11d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-frame/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-frame/Cargo.toml,225,11fe4fa7722b5cf18aeeb9824b4bd2bb0b95f7bfc36a70856af1d3aedabd0ef4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-frame/src/color.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-frame/src/color.rs,4622,3e9f4b163b5c638aa72f1a8d0ad8fa12222ebb600e4d9c0fd7983865b2c4bf2c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-frame/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-frame/src/lib.rs,11414,0dacf0bba40e12ba6af2684bb79c197b4b14e48c716ba9c24286c372c42a80b7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-frame/src/pool.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-frame/src/pool.rs,1070,52c437613408eeaa2580fb3fef14ff8e8b712c2c3ca0c5d4cba708c583c38d4f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/Cargo.toml,448,41d6db88bb93fe8505c503feaf88a438b1c0798f7c4fc18fdd070558a650c7ae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/builder.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/builder.rs,24234,c5d60f2935514440595da78ff73c6400787ef1d9b9d6e9ea496fae88b0e78718
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/captions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/captions.rs,42573,34b2adbcd4649e5c3e3cf4c603d1016b0e811dbaa4bf3926870d2d3ef192b026
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/curve.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/curve.rs,13836,4b0ee6ccc7cae1b7747384b7c7566abb906afb258c9fdbc85621e73d1505d1d6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/edl.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/edl.rs,46141,3cb8e1687332bfda5111e01e91f0e7f09c292476b07b9cc92a625799f7ff4f5e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/fcpxml.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/fcpxml.rs,110309,6fda30e3d7afe33113b8ffa129eec3ca8d8a1ca7dc46bcef2a22e87f8b89a3c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/lib.rs,7902,45f9d073f2de6bd9fbde79f9c70191a7da27e1a8bc57160514a4180c25bd75f9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/look.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/look.rs,8934,0ad6584cdf4a699471c3c3b48bb363e36de1785cadfd619989e86a719886254a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/notes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/notes.rs,13833,c843ab93d5d4945a12177092fb9242b823415a0e984b25b6c19884b51f3daad1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/otio.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/otio.rs,47938,a1d01c06c3c4def2f732b083f406e6c975817285ae063ba71a33912f8cb694e0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/path.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/path.rs,9555,866355e5f416e2182f442a5b7811bdb692c3f40511df4bd7653abe80ad1a0d10
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/rat.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/rat.rs,7904,9b8a27eac2903b919385bacc58e025e3f3b087ae823f69c9dcb3c14e2cdb0e7d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/xmeml.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/xmeml.rs,83681,4943b58194322afd170026abcd5efa648f4c9fabeb19503435b54c1cead5195f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/src/xml.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/src/xml.rs,10064,057e0787d7cf63518418cd82a3a7b6c388bd30cd975cdefb812aef91e261f5d0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/captions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/captions.rs,9710,83e7cce79a9196986c6f98b4e75e091e00bc37d74858f993edd23f6bc97c2093
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/common/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/common/mod.rs,13443,9b98c3afbb9853b0dd664f83bb1365b51eb1034c0f9f55672b291a0443c8f39a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/edl.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/edl.rs,6354,2d47bbba18bc30275ed50fb2815d0be1fd9ccbfd4980da3ff1902aa6bbd6bd2a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fcpxml.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fcpxml.rs,18359,0fdd0fa9ed3d4ab80a81f8852603d89e45cf8fefa650ef3e0540a29e73f88c67
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/fcp7.xml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/fcp7.xml,7653,c77d53c494c85c86ceaa965e58756a92ff25ad62fc8be26a4910d7ca223240f5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/final_cut.fcpxml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/final_cut.fcpxml,11144,4379e3cca35f010d97515da7fc15d5aaf798a01cadff0b3d9b27298b137873f2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/odd.edl,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/odd.edl,531,0dba4fdc8ed6508235cc5d4afe78964ec27a615bd7f2afc50b5a2c35dc896e89
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/odd.fcpxml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/odd.fcpxml,1832,1482af6c189f65ab99dfc0c93c532bedbd69d0ade915425fc5e727ffab9cd5f9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/premiere.edl,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/premiere.edl,609,83b31dacbfb30864957ba43be0bae26ccef12eaad697fbdb627b62c50404b19f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/premiere.xml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/premiere.xml,10355,d522761adbf609882ed27d24c0c4059feaf5880df974eb10d41414725d6060a9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/resolve.edl,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/resolve.edl,749,205a6a062b008d87894f9f1727716c1434c8c1da32d97ba345e67559f0a6a188
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/resolve.fcpxml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/resolve.fcpxml,3764,4dfad8f200bf8a9306ca095b16eec297bf9a6a0487c4eec72eb9a844ab3823e4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/fixtures/resolve.otio,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/fixtures/resolve.otio,4688,c6ae22ccb285e10594baa7fcde09c992f9092002d888741f7543d4157bdc3e08
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/handover.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/handover.rs,20250,c5d46c345f5b9209e9ef1237a0148c05a6247c4fbb0117f4e30c3cb0744784a7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/mutation.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/mutation.rs,5703,4876ae22a21dfab427a799b3b512136f739123f8274275afa2d790c1d2bf3565
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/otio.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/otio.rs,8816,b261b325e6f1465d48d0e3ec4a32789eb31c6e52dd50558f1861794fd2fd9530
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-interchange/tests/xmeml.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-interchange/tests/xmeml.rs,10010,33ba8bf2d10b7e43a7c2e6f08a79af55fc6e56c372128e44afd538faa2e70057
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-launch/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-launch/Cargo.toml,232,f6f92de1a133a18f58cf235616839f26f9e88c04695440e945d9512e07a55e20
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-launch/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-launch/src/lib.rs,4850,b0b183626278f31497e5a86643a8b1d9c42a7d6b78ed3ad0cea35b17ef7dbd53
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-launch/src/main.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-launch/src/main.rs,1054,a8b11a2db49ccfe76363c9d832d7f1a70316ac7dc0516f8a6961b7a3ad7c3a17
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/Cargo.toml,324,317ba9b1f421e404e00b8aa50484d15f7d83317b1cca5843ebfbc62092373292
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/SFX-LICENSE.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/SFX-LICENSE.txt,7049,7179683e8000e6bdc9bbc60d85edf0a4ac8e76f951857f54fcb775d5886f1309
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/advert.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/advert.recipe,1533,c7144442acc0d598f3b4dc26bf5e40ad2d0d3ada36126cfede56540ea4e33774
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/audiogram.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/audiogram.recipe,949,da0a74b46ea6ab76b9bd991d080a1901f61bd53591970b4a3614e2759e3d5a93
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/clean_interview.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/clean_interview.recipe,603,d6d6bf4cd74d08e7b90fa76c565c88fc24fe3659225a84b7444653cc3688f7aa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/company.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/company.recipe,1446,6166e869104139252a1d8ce6884591e80f30dfb4613cd191b47204c1f89f6fc2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/data_story.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/data_story.recipe,1395,26b34614b8a43f31505aa128741b77556d04106addc7c13f6ab17f78f875a85c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/direct_film.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/direct_film.recipe,2671,4652e206f991b069d3da388e4b79f8b0b8e4cfe7d97799793eb37d6b0ae9f8f6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/documentary.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/documentary.recipe,2140,7a33762f50234644e7bf97df254e924ddc96cc8b03c5117eccc9b107e78f5dda
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/event.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/event.recipe,1697,ba0bb34fc1d9fde1e4d87abee55d8dc1d87c17e55b638031544b5f3c7a61a6a1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/explainer.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/explainer.recipe,1521,58f03ffb3fa76a3c9eabc609b6e3ed4b1da65da2e04edc1b50cf7e8f38f1098c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/finish_film.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/finish_film.recipe,486,428e81a47f58d2c88481ca520c7b86ffa37f0f3235bb7d420b74a5b78e047d98
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/gaming.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/gaming.recipe,1501,6031abeb0c1c08c2f7ffdcbea612160e46f394973c8047c78ceb2d31dd0a482e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/interview.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/interview.recipe,1201,6a306efa0887ddab4a2607c558c4ff524adfae30a5f48dbbc24e6bbc623b49cc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/kinetic_type.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/kinetic_type.recipe,948,de59022cb8be178b9e397372241a7e063f122a3aca46cba21dc2a81589d49575
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/launch_video.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/launch_video.recipe,931,f4d5048c363074377a30c903006da8cf7cbd2d3e664773eaa00302af12c550ce
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/lesson.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/lesson.recipe,1346,a4f13fa99446aea596c60ba521c285b27d712343dd223be436f8d7d49a7f15ba
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/montage.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/montage.recipe,1251,f8a3b5d24f51291e77c430d1401d03df2f2fbf165a31f690ccf7c793e780639a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/music_video.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/music_video.recipe,1406,e8128be1b13178f28b62dc81d06423e06792f1036857302f6e9588311101f6e3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/narrated.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/narrated.recipe,1564,b8efa2a3c0c8ea9e6865927dadb61d98eada311ed0ad3b179bf953a17f3224ec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/news.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/news.recipe,1613,649dce6eb9e6058000920f34a74729082de19cdfecaed26d4b40b6faf30156df
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/podcast.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/podcast.recipe,1558,29ffc964e78833fa4b6f078d0a025e570e0efd75dd8876d364f3c323f9fa2281
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/product.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/product.recipe,1377,8b893bf08d4ee5d5ea49ae4233946ffacbc17b5521dfb46f13a8a2949df14f06
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/property.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/property.recipe,1644,718b9cc112cc0b1db648cafe36a530237187d0d75441918b297837531f2552b2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/slides.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/slides.recipe,1111,daf4e1dc41a284fb121144f66d8151922444329e6a6694f65be114f29a82742c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/slideshow.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/slideshow.recipe,831,effef42a50502d96c869b288c8a9045df1657be087b4f6bf69a7b3804fcfb6fa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/social.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/social.recipe,1269,fceb38613165d7f3d52b0bd2165127685a099cbb81a929a144f3591c7e6b4dfe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/social_cuts.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/social_cuts.recipe,551,e30b05ee653ba367a40a75a319f93ca8008d9d2a37beebe5f41cbe2a3a260c23
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/sports.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/sports.recipe,1684,7563c6aa3b26b484aeb15688b665d092bf35b291efd8fc96f63d5beed1b023d1
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/trailer.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/trailer.recipe,1234,feaf61bdc986283d3e7fc0dbdca837b30bff2ce2144560e669c94f5aed703e9f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/translate_captions.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/translate_captions.recipe,482,ffb433dadf12ebed52db5c3fe151acfb763c978d283c0beffda6ca20a60bd8f6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/travel.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/travel.recipe,1596,2c2dacf4fca89b6c09d033186ddcaf06c5c2e5ef5db660ca59f28e6961fec5dd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/tutorial.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/tutorial.recipe,1506,eeaabe5d3a148c21f8cbd64979ef4eb5442b7c1fadb09ca6d532197a6ae52be8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/vlog.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/vlog.recipe,1203,4e5c3d5190e164d38f1d38dda8dfa6cddc3764fa57dd9cd12829f2a2a8e0bcfd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/recipes/wedding.recipe,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/recipes/wedding.recipe,1691,0fa8aa407ae48a9667097863dc438c86affc13e29e9775fb36b71ba4fb6ae5a8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/sfx.pack,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/sfx.pack,3902084,8994b5c1e342bedbd394c9aea578b215e89cbc9c28a05cab2876b2b578dc135d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/data/widths.bin,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/data/widths.bin,3800,1589c35163d9d58794a29c03d502d655b51a2a6ab74a18c5c630df379fca5981
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/scripts/letter_widths.py,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/scripts/letter_widths.py,1338,16c4dc4277615832325e142665f9cc50231fdbc3b965340bc4a291b81773ea31
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/scripts/pack_sfx.py,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/scripts/pack_sfx.py,2382,fdd6edfbf94af1daea48df04d94f32c5f33fafb42dd8dd154fd535934dea2206
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/arrange.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/arrange.rs,37859,1a3b87748dc01e2cbd1221f1b85b8c6267b28c624320cad92b1e2f7dc1257ac3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/kit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/kit.rs,1273,cc73347c536ae109c861bb80d1869cdba72f7e6ef4a549bccb7c637c2106b559
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/lib.rs,5592,5d80c9be2b19e900c2a137440b8058a3415e8498b44a42b7c62512d8a064d5fb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/looks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/looks.rs,19383,e686156d36219c055fbb7baeda1151bd9b50f594fc203163c83f2462087deab4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/luts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/luts.rs,17599,9359d23226c5ea70342f2b13c4a6c14e588430e8b8592d19fea39fd3e45e926b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/motion.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/motion.rs,18788,cf7e5a95fc218984cd7bc48a7d857b83a5bc793ab58b89e9a4e46beb8458e324
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/recipes.rs,37467,9511d2756e242ee208209e79a4c48e726d00035383f143b630d77d07c3e2fe39
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/search.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/search.rs,6876,ee4c3e427cf6594d7705141185380436f7d4d5f2821fea5524b76f96d5db1eac
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/sounds.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/sounds.rs,11477,31958cb5d0299be3cf0d9b8bc285abc6de246bdbcbaec0c7be8396766dd85d77
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/stage.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/stage.rs,17993,34a5a12e2c79b8557ada2970cfcd86e4013a356d2bd452ab79c06a9927221155
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/templates.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/templates.rs,58066,879c8568e09fbc5b4a8344c04e3e9a56ea4fb4fcc09d84046e51f260a87cd1a6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/titles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/titles.rs,103233,3948490341e931e3d1b72399b6e50e8583a03ab2b697edc5f3c6c8b0a7906a63
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/titles/again.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/titles/again.rs,16643,ea3bfe23fe71b9c23fb779784b12fe3de51f6efe90c6dd70608b74060ab0d628
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/titles/chart.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/titles/chart.rs,12809,4073c0f383fd070cedae01982e4cc963da76d0aadb08518becde6e14a00ce55d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/src/transitions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/src/transitions.rs,9613,72380e069d6a02e77b3af444c0a6a0b94c0784418614e7e392963aa75e0a191a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/tests/charts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/tests/charts.rs,15286,bbbd8abe1c68bfd1f746a9b856e78ef1b5fa652eb0d75a87f61ec73471f1d9d6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/tests/library.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/tests/library.rs,20002,50b1ea650a0548e5037868b50ea1181621cb71bd33fd27d1d30c83f86b448447
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-library/tests/recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-library/tests/recipes.rs,8553,884ebb48c3d8540746114fa3cf93dd8ce77dd14161c969cd2d6d1d15ea2bff5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/Cargo.toml,422,11fb4c4b4137cfc1ce2a546dbd1114078d5d3de910f022e4ee603470f152749e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/examples/test_server.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/examples/test_server.rs,1032,1cdcb99e06bb0da25410291b9724581cccbb2523f04bbbedc45a936286181520
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/ask.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/ask.rs,15451,73526573eba69cb72de7e550eb03b7d68b36fa49491ed96a9b4b2db2bf5e637e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/core.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/core.rs,34474,de14ffc7b33a76bba190e3fc5a602203b444610781e443b2ca2a241807ffa60b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/callers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/callers.rs,3076,2a3617499cfb29857d6e669cfab648b52d31d6ea490c05082a6a60b20eba2701
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/conn.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/conn.rs,26385,e44c503808a85faf0672e4d16b0692abf50811cf504362dfc3992d545b0d7109
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/guard.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/guard.rs,9276,f896eee980ceabf176c58dc92d36195120c1ef720aa88ce234c91bb864b8a848
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/mod.rs,7612,101a429147fa0f55d26ff81d4da608ee8e5b21b9f6cbb6085dc7b285c80ad3f8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/parse.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/parse.rs,11207,be2db63349a90483a80813a2e02627a7014b339e1544a3695f94d4b0e61a84bf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/sessions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/sessions.rs,6392,1e4056b0e7e72bcea36c386bfcd0d80c7a979097c3f4efa7d955ae7073389411
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/http/stream.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/http/stream.rs,6294,0e0b9db1fa29187864e5bcedac0500213c7206d26b26b25f3a7e4d9dd3e13793
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/hub.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/hub.rs,7615,21ca69ecf09eac4aa0e30e60404dc1e7ab7e3de0abf24af44b2f325e040c8972
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/legacy.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/legacy.rs,5451,e5cca91bf2124078ed1c2acfc6ae9da63bbbdea2a6e3864f411ef3d3ea68e30c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/lib.rs,15882,3042a3f2ce2764a8bd9dc70d6605f383c3c7fe4cfd32d8d504ef07e81011973c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/pool.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/pool.rs,5154,4e17013faa648f7c4359eb6c84577af38cd7be4014ed0e520daf52a9cb7e9e3a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/rpc.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/rpc.rs,8471,71067cfabb53c103368f1fb872cd1aa234b0e8800dd2883aa5f29ac1478a7820
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/schema.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/schema.rs,37731,9e6369bd4a8a44a807a74a5230d4071d0e62ae8cbb5cded1e2732b80f282f558
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/state.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/state.rs,8321,5757dc418a434a1468e4799548062218c875861974d1680cf6001077fa718dc2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/stdio.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/stdio.rs,16272,cb75124486ea12154e7f27c7d6b8c1cce448cb48f5f0130f6b71a0ffb3f88b1d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/tasks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/tasks.rs,9092,e71e885e811e1128913d9712d5968477983b840448a8d7301213086a9cc7a8db
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/src/wire.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/src/wire.rs,11293,b79c89663e8a19c0854d4b4284bccc8e3049868f3299d0a65f8b002b5e742d37
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/tests/common/host.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/tests/common/host.rs,25029,2de69d91168f610d67ca5737363f736b048d72bb189665846ab3d863091bdf76
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/tests/common/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/tests/common/mod.rs,11559,aee7d0978eab1f567759422c56383419a379ef3cf73949c634eaa8587c36dd43
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/tests/fuzz.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/tests/fuzz.rs,12561,0887807954f4add1b25ef0e2ff85e5ddeeba9616d114cd18458d9ce0771fc71a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/tests/http.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/tests/http.rs,46203,a7cbb139045e9f11b7902aea77d7ae161eecb2d1ccf47485c68e6d4e39435644
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-mcp/tests/stdio.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-mcp/tests/stdio.rs,36338,2a9b25db8f883956b8485400f7df329ce7427e4b45ef90c0514fb5645b684175
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/Cargo.toml,416,e416227279c33f0c15e9013f4a81bb18e4604d7b3c0f9b9ac38b7a2cd25f3b4c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/build.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/build.rs,5764,30a754fd656f3e0568c5ea6da97c295c3017c2cf296ee518f0e79d4cab69b1bc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/examples/speed.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/examples/speed.rs,4012,2ee75ba8f30841338014fde8a3f3c499ab741648caecab0779207b28b222ccec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/native/vvmedia.c,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/native/vvmedia.c,64285,97cd1f70531f95118cce87256544158b6340da8077473a621eef6f351026d45f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/about.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/about.rs,1870,8ae64fbbe5a74f7a70cf22ae55d7a3745b6d291b799892858dfa857cb75d57ce
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/audio.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/audio.rs,15831,85f7652f1311788d8e41299ae5a5e8ebc6ce5be5e54a5e733e0f3afa9ad36f5d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/chapters.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/chapters.rs,5312,cb320a4ed43242a87855570dca667f0a6219c9bf0ba5c71284bbdbcf76047afa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/convert.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/convert.rs,21543,4625f63adba00d9724d6f5e549edaaf29fab97d1c60535bea228c6b41f998147
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/curves.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/curves.rs,11447,c8f562575aaf4ef2eb6336fd0af06bc609472b3fed56f837a091a8f31c99cb7f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/encode.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/encode.rs,41804,9599330a987aec58805cb3b66d47fba7b3b9825948bcc5ad2e8a797e0b92c2ed
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/ffi.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/ffi.rs,7044,6b6d7488cad17a867d92bb881ab1a162c60272f7e42465aa543fa5027be45f74
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/gif.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/gif.rs,17865,be460cf533a9a7e62964c6d42fd66df01d710400ed886d2a90f174727d6af7c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/image.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/image.rs,4349,dd3ca8a4e9eaa6b229591d527b09975e82e0820a322183a62e68b7a9f17505b2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/lib.rs,3905,f4ad9f556a71324fcde220acbe9e223ca27911f5f5433baf87ed434677714b0e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/log.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/log.rs,3852,e38fd0143a79f5adfaa373c285c3927548aeb6de6cfb256ff64b8c2660a74f15
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/pack.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/pack.rs,15075,aef5148e4b92ed151408b45951baa0dbb31ebefe4aad50c528df1fe60626dcaa
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/peaks.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/peaks.rs,1923,55163dbd4430fd133b7fb7d0ea2e1b480f1fa8a0bb91a5ca05ea384c0da81a5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/presets.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/presets.rs,5544,30cfb819aa8da1d84ae01665b4cc10f7383d46457b36e35df16fb94f46c25e75
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/probe.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/probe.rs,10257,cafec22e8b24718484bead44e9e5c381154e5951222e5dcb65993d745e9d0c60
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/probe/recording.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/probe/recording.rs,24429,8c2b2b30d5e11ba15b9d342f0b91f1096be2c6d8d342a3e0c7377de2436986c3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/proxy.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/proxy.rs,10485,651d8b111c0d8e3c6b3e5e85fb110be4652bbef69a044e229dc87ded7ac046e9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/src/video.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/src/video.rs,13181,2835abd0c4dab4334e501310877c4feb7ee168b82fb22b27a3b30c3a80854464
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/tests/bad.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/tests/bad.rs,6557,bef71288fcfb5321e186d935b5ed1ef410896662bb8aaa330b6bfa36b825f6ed
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/tests/common/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/tests/common/mod.rs,3397,d3c46e0aed96c4ddb930ac0246be5e9c6f65a7132b911a97a3f66788e2fc8c34
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/tests/parts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/tests/parts.rs,12213,01942f34356bd9bfcd8e5a6244078c668135b2a572a02b9d1cf38635516b558d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/tests/read.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/tests/read.rs,20452,ffd9c556b21edb9c6cc76b696bf7421bad34a60dd9545111bbc616b463348c73
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/tests/recording.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/tests/recording.rs,10621,988c605f71dcc9cd2815460d85cc2db15b9bd983eca2b41f2b8d666a016cb3dc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-media/tests/write.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-media/tests/write.rs,25473,6a4db92342e37cc79b96e6529be4201ca4009ea9ff634dd7909f1f9759cabaa2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/Cargo.toml,546,5399d5a8f27fb701a8521e2d117c39f59df18c3bb64138da20d94dd30b9d9fae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/Anton-Regular.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/Anton-Regular.ttf,170812,a4ba3a92350ebb031da0cb47630ac49eb265082ca1bc0450442f4a83ab947cab
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/BebasNeue-Regular.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/BebasNeue-Regular.ttf,61400,08e4623805102d819f58601e46e345648846075e363b2ceb23313c2d1c83ec73
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/Caveat.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/Caveat.ttf,403648,0bdb6b660482d31531b3945849fba5916b3ef8695da7024a9e6b9ee3c4157988
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/Geist-Italic.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/Geist-Italic.ttf,174584,a464348abe41a6392f18d04c0ac2ad3c26619357ff5fdd76aff3059116f45e62
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/Geist.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/Geist.ttf,169056,73894e0448cae90a92b6c2f8732b7bb9acb7b94c418bff559dad4a18e1de9659
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/GeistMono.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/GeistMono.ttf,171948,d00e590b8eb3a59acc329b2d044fd143ae935090b7da33199ebee27cc7de8196
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/InstrumentSerif-Italic.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/InstrumentSerif-Italic.ttf,71592,08939b8bdf534afec24ae0ef5e03f948940cd9a8fe08e7fecbad040e62327385
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/InstrumentSerif-Regular.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/InstrumentSerif-Regular.ttf,70012,498efd461f6ddfcb7a111bf9a565709d2085d48201d501ead960d93e84ffbb88
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/Oswald.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/Oswald.ttf,172088,5b38c246e255a12f5712d640d56bcced0472466fc68983d2d0410ec0457c2817
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/PlayfairDisplay-Italic.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/PlayfairDisplay-Italic.ttf,278688,a5e26dc5e2e77fb2803a0bf02fd4f81ee136ec8dea863ccdb0c59a263b21378b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/PlayfairDisplay.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/PlayfairDisplay.ttf,300724,c40f2293766a503bc70cce9e512ef844a4ccb7cbcde792fe2ea31d191917d8d6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/SpaceGrotesk.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/SpaceGrotesk.ttf,136676,acad6de1fc93436f5c0f1f4137751ef04f1aea3063e7036535970ffcfbd79f72
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/Syne.ttf,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/Syne.ttf,146980,ce5ac77142a65cab2248a1a2ebb740b1d4d9c20b52488877d3ff664d1356104a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/Anton-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/Anton-OFL.txt,4484,ee67e6ee22790b7929f1a3769ca2801d565c64b5a9096942c1adf5596de9c9e4
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/BebasNeue-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/BebasNeue-OFL.txt,4337,72082f6cb4d04be2ecf7cc7d9e1e7d73787f0af8a5a278a47cade70c16b78341
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/Caveat-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/Caveat-OFL.txt,4385,1f9d81d094273d82f3898a1ee8b598a717d050ecbf5ff7bede105b704880157b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/Geist-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/Geist-OFL.txt,4387,1781d2806a07d91c4edf4740b88449fab7d0eadad53f7c351b94cd4d4eb8c00f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/GeistMono-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/GeistMono-OFL.txt,4387,1781d2806a07d91c4edf4740b88449fab7d0eadad53f7c351b94cd4d4eb8c00f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/InstrumentSerif-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/InstrumentSerif-OFL.txt,4405,129ed7618959716959f2941fdd5b49e0ad6e6c1d78726761786a00253d865521
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/Oswald-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/Oswald-OFL.txt,4483,0fd731a904b729a4e02eaf5e8ebd06783edd9abe400e8882760160230675b652
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/PlayfairDisplay-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/PlayfairDisplay-OFL.txt,4449,566be814f8e96e93dfa16101331557eb6b5467e9e03f627c0910fe93ca12300e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/SpaceGrotesk-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/SpaceGrotesk-OFL.txt,4495,564ce565c371c5e5bbf286006565a7c9aa55a9f56e7ca58d56e05d649dd61a72
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/assets/fonts/licenses/Syne-OFL.txt,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/assets/fonts/licenses/Syne-OFL.txt,4402,cc43cdce6f91c57989af8459341c276655e34224e954fa69c2ad700831a742d8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/examples/effects_sheet.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/examples/effects_sheet.rs,16830,564656057fa71bf00f6cb0e0f72afa40642a126e1dbeef4b8abb904d5bb1fb51
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/examples/transitions_sheet.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/examples/transitions_sheet.rs,4985,ebd8164ef6214451cbe27551630b5f0cafd8746180379217c7de4cd81f233536
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/blend.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/blend.rs,16002,ea540f983f78580497cd050b7d076455438c7fca00ec7e99c11fbe64f9b8e877
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose.rs,31989,eab4dd3d649bb12f6a5ec2f01cf339860da90e6e3712d0dbf4b0c799951f2882
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose/cache.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose/cache.rs,3513,bfe7647fe66d37a2014f834c1b838e2e26f1fd655bf631424b15dc93fd004e3a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose/draw.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose/draw.rs,38716,e55fbd0f2e381412612c1ca4ee9315fc0f0377af80f9e8fa3808ef3e887283ee
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose/geom.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose/geom.rs,23763,a57acf39c04f4c1f9493b4e89ac877849da33b1fdc94c3919a0897553380ec5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose/layer.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose/layer.rs,49872,2a3cfdace229773f8f5b3a5c87bb43e4dd1e4d2749734d6d53e92b2eabc603a2
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose/mask.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose/mask.rs,18655,635a7822540351a0432d3dd2230886578fc0430a5d09dc49457d1b849ad1cb2b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/compose/still.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/compose/still.rs,5752,484e2c54909886faddedc75a5da2a57566cc2b94de5850215370e6f3ed6656d5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/blur.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/blur.rs,28098,13b304f297b1bd873f8c8f6f58ea779ae92d86a3457cea0365265ce22602cccb
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/color.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/color.rs,31699,97ecdb6a8eb021115a9f10d507c3ff0532770dedea8cdb73140e47f90bd82643
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/distort.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/distort.rs,22752,6d16ac20de428bf54b84e74c78b22860e66f95e4bde2dc5599a66e93d885583a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/globe.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/globe.rs,5827,d3742c205fde49468cb5abdd76f72b25e84ab3de18a3ef6078990d72c0aabf47
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/key.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/key.rs,20393,15518d88dfe23386be4311ddf9ecf64f87e6386ca9b56932a150f04ea163270b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/light.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/light.rs,17134,ce42dd482fa6bbb2460473f801ab88d26964b74515970b58ba9e35c8ac5bdbc6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/matte.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/matte.rs,11569,808c6c7b15fa305d7403b219ab4d206e53c64b9099e14879ed8c762e24adf01f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/mod.rs,9481,a5ca3182312015892ce335358dcc7665e8f7845f2c32848ff220be22359ff739
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/repair.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/repair.rs,14446,96490c9b38061003969d1cbeb731a779fc23755eca773f3fabdfc9ae82ac7b30
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/retro.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/retro.rs,20468,9fb8e745a37febf3b051f842a0e8272deebff2ef2ff4581ad454b6fd47e6e3f7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/simd.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/simd.rs,8866,b99ee8baac24f9f6835fc295d17cddafd3564209c3947e5a893d7dafc7a4f16c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/style.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/style.rs,29046,f9f4a4d5e7b2010fca1b2e98ed21bd9e09570ed8162086896c3ce2ffe2c5965b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/time.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/time.rs,2950,17e93006dd9c396327a7a704fb3f2fbf926dc52845569ec65f8ff81a0bcc3200
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/effects/util.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/effects/util.rs,18382,2a8e4a523f3eb37a84e1ef25a7a04904c990f25ae072ba2f3b02e439bb2dc4fc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/flow/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/flow/mod.rs,17920,9f43345d09e587ece3f72dff7185d1a082c87ad6604b1d970eec45aa28431566
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/flow/plane.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/flow/plane.rs,5347,ad687a460aeb1111c1fb0a933c725f04aa775ab5524c4a56dfe2aa97bb698939
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/flow/search.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/flow/search.rs,19846,d61849239a21fea43edebf67b0cefc7fc32ec556fe0c420dceb028df72ed8259
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/backgrounds.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/backgrounds.rs,25164,4507b9fa0437d736d1bc4b2ca6093c8a7c1caff1e1f77b58bccd870cfbcce67f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/devices.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/devices.rs,12455,ce77dc9776bc70d541c5d99061c75d1822665869a4cfd06dd7baf101ea206a94
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/hud.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/hud.rs,25466,a2e53a558ec9932dddd4a68e035c2158ac45cae381990d8f580372c11b82ba3b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/hud/table.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/hud/table.rs,34173,525b883f225fce7db7dc701c314a6f5462fda28211883ae8b7ef0a0e7543b2de
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/mod.rs,5471,41738a1b02be0715fc21db8c450ac50c0cccb85745c42051289d2ddb1e1818dd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/particles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/particles.rs,20460,6965919f6fac9222f4c2831d0f4639fa7f93f0ec9b1ef3ffbb144a51af03abae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/shapes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/shapes.rs,8701,813a59792ecd10a710ad49a210215f43313564c318c61cb6f668aaa46e936e39
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/splat.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/splat.rs,9520,914c35d08a1e3520a279687261f882e80e465b338dbd50ebe5fe3c3904d3638f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/generators/titles.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/generators/titles.rs,19176,acd218ccfa478ac0a0f817f89cc6dee6210ea52dafe4e980930c005662b6907e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/lib.rs,1555,2975f1822437d8a7b6ce6f5aa17bbe383192c10118141935356b3d18e6720bec
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/lut.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/lut.rs,8705,d8438b7f402a8b144d9406f185aff10afc34d13f995fce91f26dbaa58c630134
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/params.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/params.rs,1474,a20e9aca3bf5474f9a6d167fda554f24468a09f73eda9bd84e01725a47f86699
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/scopes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/scopes.rs,23069,7bba8ef7df7458eeabf3a668b36d4ae3afdbc13ab8f4acb2a5f91c4b5e9d23a8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text.rs,5512,7c6b8006ab2f5d01d7080600b2eaabed554e8f60d930eb4824e48d90e774cfba
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text/anim.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text/anim.rs,24768,4e4fe6083f6b1b595ebbb9bbdd6b068ed5fe96ca59664a7ba24e5cca98c95f8b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text/color.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text/color.rs,12437,ac2a4ef14edc1c15f09f5dc487230e269a2302c9969d07ce70e7d30f6952f69c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text/draw.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text/draw.rs,25174,e6171e253576dbdafac766ed1f9c210d94aee3053400324d3789a422a92a7924
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text/fonts.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text/fonts.rs,19662,c3c192959ce584635b858b4e7d15ceccaefbe9a25afe846f2523734155550800
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text/layout.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text/layout.rs,16642,e0889b1f33b46e931f5e3947cc2591d6d9fd16fc42c86f14cf0449c644e15820
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/text/raster.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/text/raster.rs,28476,720250dc083b0990c35855abdb6bdb84e2139e549b1c25a7504b3c1239df790c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/track.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/track.rs,36404,7527cb5c4ea23a36841d5f728e1c79e4b3549f536baffffd4cd18f0ebf310e5c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/basic.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/basic.rs,4673,24f465f350d5d1ff99e2b30357e20b4a1f947d5a2a711909b96beb2b4d29b00d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/cinema.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/cinema.rs,14346,9cdc04af0dda9d792fc88e2330ca06e900ae9cfe37644a6dc02ee170048c54fe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/digital.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/digital.rs,14220,056db9c9c0ab321124692050c06156d3a74962e360f9f2c98da62567abfff076
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/kit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/kit.rs,36534,6af6cc23b8c8e37409b4fee7b3c7be39107bad6c2b47a71ba35f5cfedf10c106
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/light.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/light.rs,7937,82711b3e98a5cd9b854b98082232a723420272bafbd77ed1fde15931ee6beade
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/mod.rs,4891,a82b7443256c83de382108049d87e8a53905b194d8d85013c4aad3e049d69b86
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/motion.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/motion.rs,8800,d5f09092928cd305ccf8674eb8a5ab109692ac5ca7fc72f1a564d0a4e97d68ea
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/shapes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/shapes.rs,9448,f05b3a3df83ab4699bd1d0342c1ebf8923297f88d2d62e00b370eed4bfbb5b3b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/simd.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/simd.rs,5127,b8677d952a3c81c56942c71198d3c0ea8812f3298f1e50766dfb7201bc42124f
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/transitions/solid.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/transitions/solid.rs,11552,6fb6ad0995a30ddbcd7e63e54f621b654a3b19e91df92d49078c97143758439b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/src/watch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/src/watch.rs,48401,372ea2fc88dfaea11100cb3fab6d1ee29d7e211317d00823dc3ca834dbbb782d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/tests/compose.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/tests/compose.rs,66045,4b7f534dfee2464d1b0c798b953eeb2bf695d2e0b2a3fec3bc7139f8464657fd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/tests/effects.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/tests/effects.rs,35238,f8918baf506e2fe5407b5978fd78988dfc41c1a59bab40615b4381a4de318fc5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/tests/generators.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/tests/generators.rs,36043,9fe025bf2e581d49bf0241b33f1bbb4f7ba508046d44a2e9c02f5c42fbdf2740
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/tests/transitions.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/tests/transitions.rs,27529,d1b62f2d36cb104003741baf409362bb62992f20ddb415c01827a4f76a3bc89c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-render/tests/watch.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-render/tests/watch.rs,32016,bd5f8f1fddffbe3b82f906c653249163b9532be4f551e516d73b503662ea9d07
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/Cargo.toml,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/Cargo.toml,608,1d2f278f598627b205b7687b66716b52c52cc7052f439e6504be3cec542b94df
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/fix.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/fix.md,257,4453be34098cdd645f5b62a3e1612537ac5b2831acf921236948549498d42ab7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/joins.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/joins.md,356,1e0f5b8357323398e3993394c076e60e67c570b43c66620afad11648f5daf079
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/rules.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/rules.md,1248,e265f014adc1c622bd0d346f2690953f7f53784212d088fa89c71e78ad6afd15
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/scene.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/scene.md,626,eb270270434b17fcfbbbaa44ff1d392398e49215a73ff4b84d6c7afde68c2100
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/script.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/script.md,812,173d0ce97e49bc2bdc41098185f690dce7b4b4d169ace9b940fff41447b7854c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/treatment.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/treatment.md,602,3a1d2ac725b9a640208a2dd34c448a84c334d59c4f62390221257e991384acdd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/director/understand.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/director/understand.md,548,40a9ae98ec86535b6b217f110dfe1090e7146d2920e35426cd1773e696cb2aa8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/expressions.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/expressions.md,866,d1765673494f9bf5afee68ed2bed32e0a17c31a3f5501521b55ce4786e8b01c5
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/graph.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/graph.md,1310,44ec4651e30f04134ec18d6a7bbe119134fb1977ad5ca6959902abf0b0f32492
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/docs/guide.md,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/docs/guide.md,9656,6f3db4ce1f4fc49eeaf5aee82d4d78b80b9a99d9f07f433dfacd318ae4deac3d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/alone.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/alone.rs,32993,f0beae2c82466aae9810015c8e66c9c43158c8fca9578c16a8058de548c65105
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/args.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/args.rs,13174,9174468c72174cfb34d11bd76e12b276fb8661755d6b84893b0ef4a83ab52160
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/assistant.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/assistant.rs,29561,2fdcfdabcd5b546fb3808b60de0666630958214febd24f415738eaa03c7d476a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/assistant/groups.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/assistant/groups.rs,9370,9e286d8fe598d9874b4aa8f699c6d1329fdd907fe30bad5cba730d450f55541c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/assistant/run.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/assistant/run.rs,52344,6b1d0c54b98903b911fe1ef9065895436305efb32ea42515fc1dcb46a703374a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/assistant/says.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/assistant/says.rs,24084,ef3beb0fab1535ab7a30fb2e419dc98b43bf235c8bb020b4a65608a3348f4f7c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/assistant/sight.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/assistant/sight.rs,12395,fbf71391f370cb31042fccfcbe7fbf6c495afbde035339372fcd76ff6ee89e9c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/assistant/talk.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/assistant/talk.rs,16993,61fc7c4fcd84d16f69efaabcc8db8469f8b275a6116c69fe37cf7b5c4eb93ec3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/changes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/changes.rs,24794,ca869adccd769526d05482c1b3ef3ee45d0b617e522540672af30b95f9808121
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/describe.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/describe.rs,24393,68256837dcbdb9757b3dc164fa72c9bb02a6f058d543a2406df0afb007b2e64a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/director/cost.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/director/cost.rs,6588,943d74769a4bb29a0b796a4e56b4b1914e10349683e9e13323f8419ce408774b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/director/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/director/mod.rs,22700,39d7ed18745bd8c8afd4142141ea9f6e41d1733603d3156d284be9bbbbb5c73b
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/director/scene.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/director/scene.rs,10396,4b63815822a039cabf16b6f371722d6f90aaa270f96e0b84e8286161e402b8f0
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/director/stages.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/director/stages.rs,10350,628662db76c105718cff6b65a0ea2aa4efdd687195969d6f6655646c2087bb32
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/files.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/files.rs,2115,efbbd890ce8e8d192ce93fd6bfbe11f6188748868baaa58cd37ffb377d94c074
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/fit.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/fit.rs,14254,a0da31a52f0cff73ae83f473e1a96730dee43f09c7573418a1d01fd778818790
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/follow.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/follow.rs,6520,b4e381c3d13bc9f8d5de33f76897197b8e4efea77b723c6bfc72b4315f4e7b35
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/host.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/host.rs,21826,cbb1dd63bf3be518cfb397838ae4e7b872713cfd858a57728f135e81af0e3e6a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/lib.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/lib.rs,51440,373da5a4d572485da06097833b5facbcaa3f1d88a518e6d851155f164b11de2d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/long.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/long.rs,2418,046169500119078b63916997ae46e8d28ed28622f39cef001b80e3a9e658aa5a
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/pictures.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/pictures.rs,16195,154335345914258745ae402f7af16f9942d3f087fbfba78b01ae04b994356bb9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/serve.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/serve.rs,5886,60b025b4c8ca2ddc31bc8f2d5570785e06456be18506bd4206ca791f922e2f75
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/start.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/start.rs,20568,dace54f84673db42e8297a9298efae86bfaab6ff4e78c6a148602033b1b0df38
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/control.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/control.rs,34323,cd2e4416cee28f9a2931870aca8b483a120692a44087a3e87053b20f8577bfc9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/look.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/look.rs,62897,7cb47fd707b328e861ae5f626ac01d386a8c93787a3ef4b31aa7711a005e004c
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/media.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/media.rs,35371,a5e4821bc703adb153dfa9b0a31fc67597ad67f42558779bfc56067ca3d1948d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/meta.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/meta.rs,11698,a785aa59de3681b58f149ad67090ea3bc1ce24343b8200b042e0e117f8418ecf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/mod.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/mod.rs,3406,54e97c767d9f32579e75d1546c6bdd4cbc15f49992982b63ccca4b74af8ef292
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/output.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/output.rs,21405,5c4de36d92f225288d91cdb2903b01e9f3ff8d80b21700a9e4ba8fd5b2f86ddf
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/outside.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/outside.rs,20111,cf91aa87f92d67d3df09746322e53873ec8e9a6a695142537f426623cb1a31a7
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/papers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/papers.rs,23979,d6ad7b39caf1af3c90ad9106ad24be4a6ec1f0ca50803c775a5f82647a3e1082
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/project.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/project.rs,31046,04649c564dafbd24288655bc460279907d1017d00a4aaf957e800838a65c0534
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/publish.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/publish.rs,4000,4739d8fe3f83a3e5be0582d178842202656b2546b841115c23d32c3688d102fd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/recipes.rs,7338,8aa427f6148b9a100c36f92b9b38c4bc4c53eda7ce304ffba9af76edcb86e769
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/scenes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/scenes.rs,10877,4c1b4cfecfe18191a76f69b02414b0e4b82304732e441991a2d1c55e4452dc11
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/smart.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/smart.rs,24582,8b92b80db4e5e18c27b5c8254fab447188e593fe8abfa897b1b9fc4b434f89b9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/smart/film_check.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/smart/film_check.rs,14895,3d098fce7f1e8c32c6ed596ce206bac12293a32be37450942e4737f6b1615f39
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/smart/film_check/pictures.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/smart/film_check/pictures.rs,11212,445c59066f67250061725fea87cf73625748301ee79f397f103ece7301875cb6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/smart/variants.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/smart/variants.rs,8751,5436850b38f5bfda098bedd3a302f8b94838488949f22dd06d20834503f87665
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/sound.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/sound.rs,18914,a71e851f212fe30e513fc4b74f9df558cfb15b693095f5bbe5dd01b006c300ae
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/tables.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/tables.rs,13609,84efa8074cb4524f07a21084966e1cfec24156417c5f8aa74bd9f1638ed6fee8
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/timeline.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/timeline.rs,43206,efb60b6f4ff4674bd1cb3c5b328d67fa014a803fdeceafd5bdc86f6b97d97ffc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/words.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/words.rs,20340,fea1e76301a4125cf3447806f89502d203b05950674ebd02fe1c948849064a19
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/src/tools/zoom.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/src/tools/zoom.rs,5522,0f55273a387bf4eeed57072ae6a9758ee84aafeed19ccbf087c3b27e7a066a96
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/agent.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/agent.rs,30133,48bb690d3a322f362315c38085fe60fa1c607a7764da08d761545dfe06599899
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/answers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/answers.rs,69795,c5f04ed32650242564efbc05ec2382cb3b4b22a7a571fa053d2f079aad89d8f9
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/assistant.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/assistant.rs,75895,64957f91c2eb92d06e682db52139b43fb374865c57f8c583f249523bfcf162fe
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/cards.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/cards.rs,4011,ff9a929b306da663ec5042e1dc789ddea2f0a6695bf6aead5039d2bd88a000dc
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/checked.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/checked.rs,7685,d8b6ec674701acbfb9bb8adafa9d76ebdb208f7cdb31a2ef970bbeb9be66e438
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/consent.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/consent.rs,32456,28ffbe7dcd616741c0154f7232b50507b6785d6640be8260e80150849348297d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/director.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/director.rs,24880,b5b6c9718028b62d1420ad524bb877e8d074911acbd47fec8ca9fcb364465c17
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/film_check.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/film_check.rs,23454,579dfeb838270d3d7c7e92d5847561f2b97f53325e35e554d1bdd4da1aa2a48d
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/long.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/long.rs,6416,849230d15f85de24549b4b457447f2806afa1a60e5360a0300db7848a2d60716
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/own_recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/own_recipes.rs,7234,ce1ae0dd8a5178bd75ac0d20d3a02de0781c97d808869241391cf3e37cce4ae3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/papers.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/papers.rs,18636,1150aec7c2e493a41cfa28643d3c391e30edf878a1003775c87cd56afce4e53e
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/planning.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/planning.rs,5936,f9d881b25123cfc4cecdc24112c7488b9e9529e378a2abce3d51be6d5f21a929
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/publish.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/publish.rs,13454,f7f8675d9c0c6a719ccca1a2a083249b187865ec5dc99ac2b1725133b63a4d34
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/recipes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/recipes.rs,8074,c66782250bd1126c23904a349bae97a289d1b6403720ac6c2e030ff73a4938be
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/safe_fields.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/safe_fields.rs,7515,bbe1752822cb23874f746e2688dc46add4f7e05ce0cad8679a1c1850423c20e3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/safety.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/safety.rs,29282,209d2b20ba5ba65f912fa76602bebdb74db5f245cc07ed2fae90c60925574ab3
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/shapes.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/shapes.rs,22374,018d722182df1eacba8827ae3a746585e1d92efa0281f75037b0d8ec2b7f48b6
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/sight.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/sight.rs,30382,662975be1edd78e538c4f25c4efdc614ef43df7ecf3f1362e9edfd8dec27c205
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/surface.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/surface.rs,52070,423d4f977fb91c951e080d8d8aaa2cc1f4948d7538b6a124e5d274868fbc6cbd
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/tables.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/tables.rs,18708,17d142ddc840b57973aa67c894a1c1601fdcbb2c877c08709a715039b8b3db61
vouy-video-0.2.0-source.zip,VOUY-Video/crates/vv-tools/tests/variants.rs,vouy-video-0.2.0-source/VOUY-Video/crates/vv-tools/tests/variants.rs,15091,a61ad21493fa3e652808c8253b06186c4e90515b709da9d205038e266c53e745
vouy-video-0.2.0-source.zip,VOUY-Video/docs/PROGRESS.md,vouy-video-0.2.0-source/VOUY-Video/docs/PROGRESS.md,6016,5ae917a2b8ee4dc73b243401608b0d89ac213bce293c78557504216e02c94ef4
vouy-video-0.2.0-source.zip,VOUY-Video/docs/ai.md,vouy-video-0.2.0-source/VOUY-Video/docs/ai.md,42441,047b26534ca785be8ab607f049f4ed99b7ffa15c93d4b63d6eac5f74890682b8
vouy-video-0.2.0-source.zip,VOUY-Video/docs/architecture.md,vouy-video-0.2.0-source/VOUY-Video/docs/architecture.md,19085,02280bbb4502df7066dc5af4f5977da8d8272fb5ecae3a5989daf5d7ce510ea6
vouy-video-0.2.0-source.zip,VOUY-Video/docs/benchmarks.md,vouy-video-0.2.0-source/VOUY-Video/docs/benchmarks.md,7951,3d5e7b73072c887b8d7982deedda01c4f36ec3c5f188be41ee7f92a1d8f06f74
vouy-video-0.2.0-source.zip,VOUY-Video/docs/building.md,vouy-video-0.2.0-source/VOUY-Video/docs/building.md,2527,e08c26188c24da56bc640ace937948f42e2d5ab4b82e25649d385fffd6202caf
vouy-video-0.2.0-source.zip,VOUY-Video/docs/control.md,vouy-video-0.2.0-source/VOUY-Video/docs/control.md,26797,9e292df4166a8b4bede4bd90ec6effcbb9069496f1f5694ccef869e41642177e
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design.md,vouy-video-0.2.0-source/VOUY-Video/docs/design.md,181599,3e379b4c4a52d0f6ad404ad13a8926346d05ab8d1e1b8ad63ef36c5b7fd1602a
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/01-editing-trim.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/01-editing-trim.jpg,208745,6bd449f1a10b31b6e2f7d112b2dbd0d664f169be59d934db2b68582171d46556
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/02-editing-trim-1280x800.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/02-editing-trim-1280x800.jpg,143192,665385fe1f04003551d4a2ebb87f71a60887da03524aa74b45935b3afb3ac8fb
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/03-editing-trim-light.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/03-editing-trim-light.jpg,215819,1ebe0e61d0d0046134ac6afd9516389f9063be9635f295be6467e8bed7de6a25
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/04-sides-closed.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/04-sides-closed.jpg,162024,016ca6cf5f124f573db8957becd3b4f9dd8527077c9d15757d848be5ee04c086
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/05-thirty-tracks.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/05-thirty-tracks.jpg,204259,0e77484bf858baa6bb7b603b867f7726893955ba413468435cc9d1388986c970
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/06-tall-film.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/06-tall-film.jpg,198337,47365b7e76e4058d46426cb5c46e6ba776e5a9265cf2e5d6793526ec6080786d
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/07-first-minute.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/07-first-minute.jpg,67051,aa48022bee40b6c8e347d5dd4d2fe42153d2dcc8d823ebb3b15f38895de8855a
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/08-start-page.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/08-start-page.jpg,80460,60ee2dcfd43c609392938c7459dfa13cae082650da1f7a1c7cef294979593dfd
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/09-left-side-lists.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/09-left-side-lists.jpg,211998,1de3fc21a1957d99c414986963a7c304dceb829f0291c5ac043da6e7c6ec66dd
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/10-whole-film.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/10-whole-film.jpg,244612,f10ddae7e62ae4441a446de3701f4b93e5ec30d92c9323de5841f4b61ed25e5c
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/11-hand-over.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/11-hand-over.jpg,223197,47e4948820e850503dc26bb8d147f48b3b42b2431eaace8550e955825e1e47f5
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/12-ai-edits-scene.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/12-ai-edits-scene.jpg,315735,d2a6195312311ef093b9e91a5bf7719f4f86ea64fd8163ef94995efad4c4c427
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/13-ai-edits-scene-1280x800.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/13-ai-edits-scene-1280x800.jpg,201834,b343c7d57ba0b8cd9545e31a05a954ffee08cb8ddd5e192bc63ac673a5f3e8f8
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/14-ai-edits-scene-light.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/14-ai-edits-scene-light.jpg,322682,c264f99550cd2cf031001a9e7a60c2af3b832251337c0f3b16d92cfecf3bd89a
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/15-ai-paused-note.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/15-ai-paused-note.jpg,213472,102e07a46224c0a8d425d35871e4d931fd9698ecb0f5afb2c27e344e2e688915
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/16-since.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/16-since.jpg,256261,72397faf85ccaaf15fb5562500e4286138412834f33d82f833d4cdf68040c00f
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/17-colour.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/17-colour.jpg,224515,04aadec41b8a67f638b3108f4de805ac78314067f166fe5ce231f4ba65a10487
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/18-sound.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/18-sound.jpg,198013,1a243b4bd26b30920788fbd05d7fbedbb3b206c42daac962135c43ccd6352926
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/19-sound-1280x800.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/19-sound-1280x800.jpg,140131,0f831f63ddb58a959c5a5e2f8470eba7f1516086f93fe1fac568aee8564a10b9
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/20-movement.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/20-movement.jpg,142333,364b5af11fcd2aff6799833bc69344a52dc5f5d1f992f82fb04fb877a0702dd3
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/21-movement-1280x800.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/21-movement-1280x800.jpg,107444,012a9996fe855ef4af09fa74ee95ed5ea8c3e3171b9715f7a111678bd96ccf5b
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/22-words.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/22-words.jpg,276845,9d9b908df889abcd123257b63090a75a8af909079972b8d9c5b65a42fc536693
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/23-masks-and-tracking.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/23-masks-and-tracking.jpg,192590,87df9f1e28e572ea247d80a1d851a58742721083aa67d1fc4f807a727d577c68
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/24-all-settings.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/24-all-settings.jpg,212819,64f5cf3c0f7b25c6f9e57552459de1f7db8cad2b6054b2db2806af2354ac7a71
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/25-all-settings-graph.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/25-all-settings-graph.jpg,199968,f3ad949c0558caab541e2118365aa24363ff64545f28a5f4cd39b4a0f43e9e80
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/26-cameras.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/26-cameras.jpg,183998,a78b6945c2c103bc601aa5fcef8465e869530c10f08909e87563fc4a60d2ab10
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/27-export.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/27-export.jpg,229406,77c2c694ddccab916f8d0d15bf5ce740e26647fb6cfdc10b6391f446f894ad0c
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/28-export-1280x800.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/28-export-1280x800.jpg,161492,cae1b478002451c487ceaed3f15559337d5874f003190b8310bb45bdfbd7f7fa
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/29-settings.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/29-settings.jpg,136061,a1c9c17443526ebc710ccfabc52cb0ee5a4887c195b89422582145c7c04173b7
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/30-library.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/design/30-library.jpg,227305,c58ce9d5ce78f14ea98a1fb73bd2db767ce5344996b244a6ca05300c9394a1f1
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/contrast.py,vouy-video-0.2.0-source/VOUY-Video/docs/design/contrast.py,8259,196476d237296644b68bc28c72d8a451530846523c4a8d4b8637e5f334603fc8
vouy-video-0.2.0-source.zip,VOUY-Video/docs/design/tokens.css,vouy-video-0.2.0-source/VOUY-Video/docs/design/tokens.css,12528,d0b2c3a80b8aa7171d046539ba9603387774627010585bf691a7bca077e926b3
vouy-video-0.2.0-source.zip,VOUY-Video/docs/features.md,vouy-video-0.2.0-source/VOUY-Video/docs/features.md,7874,72c345af1b837590d5a19dcb04ed3e889be07f60652fff869768548e49c63771
vouy-video-0.2.0-source.zip,VOUY-Video/docs/films.md,vouy-video-0.2.0-source/VOUY-Video/docs/films.md,3677,40b0f68f5493b15eb25e2f010abc0d6f404b48b1acd21a826652c125a215a06f
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/agent.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/agent.jpg,132332,fae1678cc2b11e367a0493aeebe1a1738d602adaffe0432b31739c6a3378fa8e
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/assistant.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/assistant.jpg,236128,7fcfe1fe4fff23c137d3318bd63f9adafe754c841522e47f0f589d91dcd2d721
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/captions.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/captions.jpg,267772,f85c12c680378a9fb7fdc891fad95ecd76c226c15a9e8034c26f44b58397e0ab
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/colour.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/colour.jpg,321571,fa4d206bc7657f0b56b039d65387c43bc75019d7e1b88c4fde433b1b7ed9df9b
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/deliver.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/deliver.jpg,308927,bc898db21ef74922035021be0db728d6d585fb67b1c4cb6b87383ba3bf9932b7
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/edit.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/edit.jpg,340680,7b7071fd339e6bfde45ece42418f36d63920c1f1a7213222371208710dfc7c6a
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/light.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/light.jpg,303116,ad6cff0a20a00bf04227406bbde4ca92cf63670771a9e094bd12d9e02d37b7f1
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/motion.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/motion.jpg,232711,c4a529f1f6e578dd70c27bc57419327eae16bcb8b7c308dfad9cfb60e2d5121c
vouy-video-0.2.0-source.zip,VOUY-Video/docs/images/sound.jpg,vouy-video-0.2.0-source/VOUY-Video/docs/images/sound.jpg,275427,073791937aebb34e0c86e5eb007e395bfac27511f506172db2bd545279373deb
vouy-video-0.2.0-source.zip,VOUY-Video/docs/manual.md,vouy-video-0.2.0-source/VOUY-Video/docs/manual.md,20548,a06070dcb7d4fa04a984bea7aae130d001808ac009f7a0b38701479d7bb77f16
vouy-video-0.2.0-source.zip,VOUY-Video/docs/mcp-tools.md,vouy-video-0.2.0-source/VOUY-Video/docs/mcp-tools.md,65493,2ea777a8e4e540904d248566ae8cae463dd4cefb23be04d9c2c6cf1de4ef8ccc
vouy-video-0.2.0-source.zip,VOUY-Video/docs/mcp.md,vouy-video-0.2.0-source/VOUY-Video/docs/mcp.md,31615,ba752d4ceb929fefcd42ecfde076e451503f97880f77ba733f68eb21203ab29b
vouy-video-0.2.0-source.zip,VOUY-Video/docs/reference.md,vouy-video-0.2.0-source/VOUY-Video/docs/reference.md,12167,345afaf4f1749d412c4b5975fe22dff78cf8184c0c49e17c004b1243ab41c791
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/ai-editors.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/ai-editors.md,47525,023fc32f2b17327d41dd6bcc51e032aff2928eea7104c40de3e908cfa1889a0e
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/assets.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/assets.md,21551,674c1ac74fc1ec7e894f0656bf7f802a6e4eb96989daa98848c71ceef521efdd
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/design-guidance.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/design-guidance.md,6873,d6c69a7b1227703eea7d09d9b808831f4fa15c6fd9edfd5755ee77d542fe0d1d
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/feature-matrix.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/feature-matrix.md,25087,44b02fb290b32a3ef78f022c75c0265f6c4dd883b920b44877f94de875060fc7
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/mcp-implementers-guide.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/mcp-implementers-guide.md,90106,3601a8b038561783ad79bb80a8a325508a70792b9f937a515b5786f9be9f3865
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/motion-vfx.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/motion-vfx.md,51051,04f87c6083885db35bf84e5682f15e7c011fe6863a9409ca0b1e9f39c73df8e4
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/nle.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/nle.md,27923,9a98307a331ed8fdba3bd01f778e461bb6684706c25bc15e5db719d39e94e72d
vouy-video-0.2.0-source.zip,VOUY-Video/docs/research/providers.md,vouy-video-0.2.0-source/VOUY-Video/docs/research/providers.md,53126,7f67ab0186ef74e1de92b32cd151e6f0400fbc16f44ec51cc1507e4f8877a21a
vouy-video-0.2.0-source.zip,VOUY-Video/docs/roadmap.md,vouy-video-0.2.0-source/VOUY-Video/docs/roadmap.md,10143,29c66c63178790954c6d040cfb756f7cee35a0b4689989080305fff173413027
vouy-video-0.2.0-source.zip,VOUY-Video/docs/shortcuts.md,vouy-video-0.2.0-source/VOUY-Video/docs/shortcuts.md,10923,1ac66daeea9ba9415901d50789c5903d8e3d6f5c9064293278c082a472cf91f1
vouy-video-0.2.0-source.zip,VOUY-Video/docs/speech.md,vouy-video-0.2.0-source/VOUY-Video/docs/speech.md,5743,05cb9180126751099e1f5977c58ead0a6613a2377f44762a03f4e583ad2f42c4
vouy-video-0.2.0-source.zip,VOUY-Video/docs/testing.md,vouy-video-0.2.0-source/VOUY-Video/docs/testing.md,9004,fafacba3c2f101eb5113e0c97ed71aad93eae6c0f10b10cd844d420958788f87
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/eight-minutes/captions.srt,vouy-video-0.2.0-source/VOUY-Video/examples/films/eight-minutes/captions.srt,2783,57432787ea46206a7c4e0bc9f5f635dd70a357531d89e1d7e644f44dd6c733ac
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/eight-minutes/credits.md,vouy-video-0.2.0-source/VOUY-Video/examples/films/eight-minutes/credits.md,2357,741dfbaf96ec4bdfdb44aacaffdb8bdc13ec97c54f7a50fb84d9d206625926e5
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/eight-minutes/film.json,vouy-video-0.2.0-source/VOUY-Video/examples/films/eight-minutes/film.json,261621,445f5208ff36a92c51a69aa5169dd04c1854757290991b9d7b505f3882ebbbef
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/hard-cuts/credits.md,vouy-video-0.2.0-source/VOUY-Video/examples/films/hard-cuts/credits.md,1229,007a4147e5c5c5d6deb306fe6d3a03d9312c7dcb5116c3eebf27586b32ad508c
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/hard-cuts/film.json,vouy-video-0.2.0-source/VOUY-Video/examples/films/hard-cuts/film.json,105456,09306a25fae01df295a60802e2a9053a3162be6fa45447e02b677204689e63ed
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/launch/credits.md,vouy-video-0.2.0-source/VOUY-Video/examples/films/launch/credits.md,2540,06e06bc1f25501921ef8c340b2667a33c313e520494970dafac26d9ee0750e2d
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/launch/film.json,vouy-video-0.2.0-source/VOUY-Video/examples/films/launch/film.json,258355,ee1ff37a4912bef985df8bfae501d52fa3361c38fc45650bb0bf945cc3ec3238
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/launch/window-dune.jpg,vouy-video-0.2.0-source/VOUY-Video/examples/films/launch/window-dune.jpg,465056,8aa1b0cb4cc9a18c67087653d387603a1fe19bf8cbcb934779485e99a1e967b9
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/launch/window-launch.jpg,vouy-video-0.2.0-source/VOUY-Video/examples/films/launch/window-launch.jpg,462675,c09600c49da311a535396eb33cfc59ca879395a65e8dcfc3afb65bf97c6e516a
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/tour/credits.md,vouy-video-0.2.0-source/VOUY-Video/examples/films/tour/credits.md,2090,6ba96824045121c4cd838830b999dc4e9f691a91a8c938a43c17f7fe54fc6fdd
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/tour/film.json,vouy-video-0.2.0-source/VOUY-Video/examples/films/tour/film.json,140149,49c7970000f3778fee092168bb1d1e7d9de4295f96e1afca91c6ec9b3540c658
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/type-and-shape/credits.md,vouy-video-0.2.0-source/VOUY-Video/examples/films/type-and-shape/credits.md,889,d62e8e9d90abf79c89ecead84cc4491fd102848b66a5260b963b76c952a8068e
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/type-and-shape/film.json,vouy-video-0.2.0-source/VOUY-Video/examples/films/type-and-shape/film.json,407018,b56ca35adaadaf230a3b06c277a1655ccfd870fb6ecd9576531705260ff2a0e7
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/vertical/credits.md,vouy-video-0.2.0-source/VOUY-Video/examples/films/vertical/credits.md,1175,2e5b1a327fc4cfc92f95b4d111bfd74e0f583138b8ea328e50b475eb782e1081
vouy-video-0.2.0-source.zip,VOUY-Video/examples/films/vertical/film.json,vouy-video-0.2.0-source/VOUY-Video/examples/films/vertical/film.json,72127,d4dc94bb9fdea761ab3e00287ac0f61b8b5ff8061d32c56059e63083943f85e0
vouy-video-0.2.0-source.zip,VOUY-Video/examples/mcp/README.md,vouy-video-0.2.0-source/VOUY-Video/examples/mcp/README.md,728,cbcb226c6ab7b33b45a1e591f710630b7de2aea968c82bc7e927041207bb7bd3
vouy-video-0.2.0-source.zip,VOUY-Video/examples/mcp/codex.toml,vouy-video-0.2.0-source/VOUY-Video/examples/mcp/codex.toml,79,acab06207d552a643279cc4eebfc2a1a4789a499b295ba41773880bd8dc5c4c1
vouy-video-0.2.0-source.zip,VOUY-Video/examples/mcp/headless.json,vouy-video-0.2.0-source/VOUY-Video/examples/mcp/headless.json,185,2066580f6b3408e3ff539c1cb346279e55e3e150ac9b3530f0fed137c1be323b
vouy-video-0.2.0-source.zip,VOUY-Video/examples/mcp/http.json,vouy-video-0.2.0-source/VOUY-Video/examples/mcp/http.json,183,f3d17dde931db12bbaabca4e8a03fb274c41dc19b18a8cf528cd3cea125e8311
vouy-video-0.2.0-source.zip,VOUY-Video/examples/mcp/mcp.json,vouy-video-0.2.0-source/VOUY-Video/examples/mcp/mcp.json,121,6bba514460702d5bb09f02e1a2bf76cd804c40243864c5971e83d2aaed819406
vouy-video-0.2.0-source.zip,VOUY-Video/examples/mcp/vscode.json,vouy-video-0.2.0-source/VOUY-Video/examples/mcp/vscode.json,141,0479dab0cc03d9c767b676cbf85ba4f2d95cd6c2c69db7a0f3619fdef3920dc5
vouy-video-0.2.0-source.zip,VOUY-Video/examples/scripts/first-film.json,vouy-video-0.2.0-source/VOUY-Video/examples/scripts/first-film.json,677,91d26fbec0fa680fed5a2cda1d97691ac3a82cbb522d07003fcdfa595177fccc
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/THIRD-PARTY.md,vouy-video-0.2.0-source/VOUY-Video/packaging/THIRD-PARTY.md,2879,8dcef417cb3337110182c0bacf424032ead0d6821e0a86d012e29e34494e299a
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/icon-128.png,vouy-video-0.2.0-source/VOUY-Video/packaging/icon-128.png,3355,9aa895e795d913a7f4fd7e54ba5550570844fd9a7a4361f86ae352c8e02af554
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/icon-256.png,vouy-video-0.2.0-source/VOUY-Video/packaging/icon-256.png,7038,d618c1b98836b663e4b5c096d2d02a9b6d6a1c6bd25723bc98e3a17bf557f648
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/icon-512.png,vouy-video-0.2.0-source/VOUY-Video/packaging/icon-512.png,15536,944085e0f92032389b70062e65df58a971dfdad99681f927310bc4b5ad8bf802
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/icon.svg,vouy-video-0.2.0-source/VOUY-Video/packaging/icon.svg,675,08baffe46521da0883ee96c7fe49d3cae86badede0bff8b1bc1e5a07c57ef9e4
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/linux/install.sh,vouy-video-0.2.0-source/VOUY-Video/packaging/linux/install.sh,1248,1d8f2d9f914afda3ccf6cda73555e98c7cc57effe380eb31884f5c38108657d8
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/linux/vouy-video.desktop,vouy-video-0.2.0-source/VOUY-Video/packaging/linux/vouy-video.desktop,342,d1d48fbd72123018352f9f9560761669b7b7bc7bad17b918e2f777c6a9f9d0d6
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/linux/vouy-video.xml,vouy-video-0.2.0-source/VOUY-Video/packaging/linux/vouy-video.xml,271,0df8ac25416b795d62ed97e11b281ad3720fa2fd4442e0aaa6bb094e13c6e0f3
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/app.rc.in,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/app.rc.in,575,b51f449f7ce36813ff8d59b54984a46b4431e2397b08679fb0a9b39c08af0bd7
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/cli.manifest,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/cli.manifest,783,c7f48c73a1a82e9d9887aa026497d0f498eac2a7f8c91f1cb72ab5a58692a509
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/icon-small.svg,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/icon-small.svg,481,97ed4f4dfd7853890673f987600a573e98688c9e82dfd1bad3e11b1a54890a1d
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/installer.nsi,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/installer.nsi,5447,7506521ee9962523beed15196ee0059858e25d5e550b17ceb04fb970a6f059ed
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/README.md,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/README.md,1312,65ec8dab436814ffd4cb75f5f6bfab706293c1af1717ae88855a06df37849974
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/VERSION,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/VERSION,153,4ef0c20a10c9b10d3e38bfa1f4261d64e067763674d9aca3f244c6a265b12098
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/hlslc.c,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/hlslc.c,2548,507cbbc141956055cc974d930e772fd86a47dab1e52e6506f49abf024372dc8f
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/monochrome_sprite_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/monochrome_sprite_ps.cso,1804,71e93a831745c215bb781693eaaf6a7061b551e5225482049418442459a70055
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/monochrome_sprite_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/monochrome_sprite_vs.cso,6280,1ac2478804c5c0c8427b1b62395332ff4c64a405d5cbd923983a4da1fc222ed7
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/opaque_quad_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/opaque_quad_ps.cso,448,1750613cde0c6425f619ffcad4ef68ce9bb7ec05dfddbeae209127de81499029
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/opaque_quad_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/opaque_quad_vs.cso,6424,d8935761e4b3d75688470482db70f0054ddfd1885d365cc0af54b472f32e1dcb
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/path_tile_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/path_tile_ps.cso,13072,7b682bc898d9a152787ba5ea34d7537be6834542db8d8d626df36001ff9f0be4
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/path_tile_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/path_tile_vs.cso,11980,b1d2e18de28dfbd98e403f3f0ceb331c2c522152bd8588efacef18aee8e7d1d1
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/polychrome_sprite_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/polychrome_sprite_ps.cso,3176,fee95e72ace240498dfb39d8db80f196dc0b504012ed52e996162576ad6111a5
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/polychrome_sprite_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/polychrome_sprite_vs.cso,4280,4f3f9d9cd1d8f2d01cdb73fa25ce302ce3524fb753b32b4aa76ce326db908e60
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/quad_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/quad_ps.cso,16116,94b8e46166e6996e1a00b10f779ae8a32774615ae4742bed72e71da63ad2dd6e
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/quad_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/quad_vs.cso,15092,2e6a0c13acac4600b2f0fb3a9e3b71331c157a0b784cf2f8d1eded05bb840945
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/shadow_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/shadow_ps.cso,5992,216b6462f622d4d3fd4572fd244c50d47c28a2abe3b4b421c9c172fe119cd06d
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/shadow_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/shadow_vs.cso,7272,806fdc781e31a3c3fb754b987d1061cdaffaccc728450242570052b5d7adeab3
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/subpixel_sprite_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/subpixel_sprite_ps.cso,2068,4bc7e6eb2bb787a7bc198695b64437b011d7c41c44ba4558cff03239053e842a
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/subpixel_sprite_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/subpixel_sprite_vs.cso,6280,1ac2478804c5c0c8427b1b62395332ff4c64a405d5cbd923983a4da1fc222ed7
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/underline_ps.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/underline_ps.cso,2232,d34cd7673b274766662d6637d45ae263dc81c7e2635725b9ecc4f1526d812f21
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/underline_vs.cso,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/underline_vs.cso,4740,f3b91eca6c49a055bfac10e27a82fe0fa93763eb462bddcf647960d26eb1db50
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/shaders/vkd3d.patch,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/shaders/vkd3d.patch,4177,e1188c34142eb2b0412c067452daf743a51afb872c2876771ebbea25711444c3
vouy-video-0.2.0-source.zip,VOUY-Video/packaging/windows/vouy-video.ico,vouy-video-0.2.0-source/VOUY-Video/packaging/windows/vouy-video.ico,118225,c89268cd199160dec8840de52d9f274164a77b0e961ff90ca20cee7fc35f049b
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/benchmark.py,vouy-video-0.2.0-source/VOUY-Video/scripts/benchmark.py,7388,b3014cfa36b6690dc0f2fe00baa88eb7e8abb12508534de6c53ea48b2e9873c0
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/build-ffmpeg.sh,vouy-video-0.2.0-source/VOUY-Video/scripts/build-ffmpeg.sh,9379,bb29103f7697b83e633e95375dbe09053b788e0c96a6f93b423cb940dbce0a64
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/build-windows-shaders.sh,vouy-video-0.2.0-source/VOUY-Video/scripts/build-windows-shaders.sh,3385,0cf67e3496540e3ad6e216508ef37aa868ddf9c0c3141ea1d669d8b321468d61
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/licenses.sh,vouy-video-0.2.0-source/VOUY-Video/scripts/licenses.sh,1867,1159d201d634c2b06b3af9989c1b6dd0e33944195faa9a8210a9b464274672e3
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/package-linux.sh,vouy-video-0.2.0-source/VOUY-Video/scripts/package-linux.sh,3432,989c8c333a008da989cd43e1a71ba1c02035c3d9f5232b432f60a998e90464e9
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/package-macos.sh,vouy-video-0.2.0-source/VOUY-Video/scripts/package-macos.sh,2886,155534651d4c6cb695e423eb75c7efb0294d52b5c69d1b240d3f6997bf63038f
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/package-windows.sh,vouy-video-0.2.0-source/VOUY-Video/scripts/package-windows.sh,5406,cf327023198e40bf189046904eceee94dc1f74996369d01544accc469ad038dd
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/reference-docs.py,vouy-video-0.2.0-source/VOUY-Video/scripts/reference-docs.py,2559,58455a24949ece230b664c6dcda0d186df5c79e739181f57660ae204be470511
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/shortcut-docs.py,vouy-video-0.2.0-source/VOUY-Video/scripts/shortcut-docs.py,9952,e58fb8ce5d3c6af8dfbc63946954e7b53b4ca67d5ffcd3393a81daddff75e337
vouy-video-0.2.0-source.zip,VOUY-Video/scripts/steadiness.py,vouy-video-0.2.0-source/VOUY-Video/scripts/steadiness.py,10659,cbfb5ecc72e32e54a3a080fcfa7cd5d7c3a9b8c0bce868e4f64ebe525cafd8c8
vouy-video-0.2.0-source.zip,HANDOFF.md,vouy-video-0.2.0-source/HANDOFF.md,4972,eb529783c2e76266f0368b41edc6544392526e5feffa1d929af43f48212dbbcb
vouy-design-0.4.0-source-only.zip,vo.uy-design/.gitignore,vouy-design-0.4.0-source-only/vo.uy-design/.gitignore,37,a6e77dc48cd0a58a31afcaf7aa39c864f863b0b09adadf23ed7b1dbf0206dba2
vouy-design-0.4.0-source-only.zip,vo.uy-design/ARCHITECTURE.md,vouy-design-0.4.0-source-only/vo.uy-design/ARCHITECTURE.md,28219,297e85c77df1d49246e32e7df65a9811777abb513527c262196ff51ec1420962
vouy-design-0.4.0-source-only.zip,vo.uy-design/CHANGELOG.md,vouy-design-0.4.0-source-only/vo.uy-design/CHANGELOG.md,16992,875d93110e56f7bc12adf70bc37dfd55ce7e31a7e67606f985551546f0176510
vouy-design-0.4.0-source-only.zip,vo.uy-design/CONTRIBUTING.md,vouy-design-0.4.0-source-only/vo.uy-design/CONTRIBUTING.md,4383,5c26df0adde3624da6e0131303a470a1ce169a75f311998b014828c98024ee8f
vouy-design-0.4.0-source-only.zip,vo.uy-design/Cargo.lock,vouy-design-0.4.0-source-only/vo.uy-design/Cargo.lock,187601,e19969e22ed55927c004fc44cec066f0ee8a0b5e558269f6edbe01b95a4a854d
vouy-design-0.4.0-source-only.zip,vo.uy-design/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/Cargo.toml,4047,ac21ae7cf64866f65ec7d43463e2e6bbddf68455db2391f2ac17d4a8926881fd
vouy-design-0.4.0-source-only.zip,vo.uy-design/LICENSE,vouy-design-0.4.0-source-only/vo.uy-design/LICENSE,626,d726038bd89ac01e6679085baae31596787d5581fb11f4950c90bafee8c47acf
vouy-design-0.4.0-source-only.zip,vo.uy-design/LICENSES/AGPL-3.0-or-later.txt,vouy-design-0.4.0-source-only/vo.uy-design/LICENSES/AGPL-3.0-or-later.txt,34811,911683c00ae7e21cd183480784299cc8e276ae239ea4bc09acf6d13b0154e9a2
vouy-design-0.4.0-source-only.zip,vo.uy-design/NOTICE,vouy-design-0.4.0-source-only/vo.uy-design/NOTICE,2753,fd99ec47502f051a2a819d19d2a800e38e6dfbcb2f1f6ca2039b5adba21daf72
vouy-design-0.4.0-source-only.zip,vo.uy-design/README.md,vouy-design-0.4.0-source-only/vo.uy-design/README.md,9486,85f23078238aa39504258de733ad8a019e09e4604cd45a7b29aef2059e3eafab
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/app/Cargo.toml,903,4933042bf40367d80ed714e002987a08fe5ad1ffe2c2971ba4d863134b38318d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icon/vouy-design-512.png,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icon/vouy-design-512.png,91270,61d063f10960ceb3818a2dc7a85e2cb25cf85cd533d4cf56cb1d767b03ac19da
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icon/vouy-design.icns,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icon/vouy-design.icns,454028,9527998b894467c7625e4f427c204ae30a423b13bb4ca37b35ce1a5e69f96528
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icon/vouy-design.ico,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icon/vouy-design.ico,53215,ad62a75251477eff27701bf103e3c7191d0aba3f3ceeca45e758f550b0fb040e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icon/vouy-design.png,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icon/vouy-design.png,241771,14c5ad6e84fd4fcdf39915e15245b3d14fa0ef80501c8cd6e649dffbd24969ed
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icon/vouy-design.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icon/vouy-design.svg,5430,82962d9699f1e9638c4a4d9673f496b68f0ff8ce412bf76d69ebdeea7edbe755
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/alert.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/alert.svg,469,cf3563bd3bf99cbaf3d43a013594f92d424e30ad89c1e898084d6341160ea63a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/align-bottom.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/align-bottom.svg,300,fa86a5fd7da7d94bf18ce9e11b2aa7d41c05326567b4f36f364ba96151d8c36e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/align-center-x.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/align-center-x.svg,339,fbaf8e731bc72e73e343580f0a6aabb4a231d7eb96ff848e3f4c94db4c961860
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/align-center-y.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/align-center-y.svg,339,54ba055b16fbc271ee8972969520eb43dbabc53d611c0df649b8f28a45190cd6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/align-left.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/align-left.svg,299,54f59787953b6cb65920b0482df82325459f3ea45e78b0b4f51108dc9c3af16a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/align-right.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/align-right.svg,300,7386e420a9512bfc4d7cf28452e6a02bf9f5e92487f05f70347cbfbf4cafed23
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/align-top.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/align-top.svg,299,0900afacfb5eadd954e9d550f08df79387bc730aa2fe696388a1869e2dbb2b7e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/app-icon.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/app-icon.svg,255,0829df65a536e49e9f094ca6f99943c36419a6cecfd18be4f9aad157b0cb79e7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-curve.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-curve.svg,226,48432f2ee0658b7b812c187ff3c0a43c313772de9e58590ee802aae3c5bace14
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-down.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-down.svg,200,ecc93c4e49f3ac466ee4541392c240666f90a972edab0aa75ea4288f787ffc37
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-elbow.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-elbow.svg,244,52687258026b17f1aad8ab6bbc92b727aadf1a6ec6211e670d2404b623da9ea4
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-left.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-left.svg,199,a67922d6e33620fa46dfd9aecac177b281a832df741943123f4a3e618b736d77
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-line.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-line.svg,228,86f34597d1f13ae5a508ff29e47bbb75a79071b9b72cbe1476bc7ee09724a6ab
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-right.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-right.svg,205,b1e3177c5b86b21e2e1e73cf17ad510305cd70eaf9896bb3566a44d0368742d2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/arrow-up.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/arrow-up.svg,213,9b5791211a97e2b4655be4be50e6724bc4629e477741580d193cd780f09050a8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/bend.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/bend.svg,314,74e07c18ce75ff939b8721907ca199a778f6d55f6548afdf183a409997af64c4
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/bucket.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/bucket.svg,412,5391fe17a61801838c6b9d9e5cfa58d6bf43ae32803aacaee5e33d3013c79876
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/cap-butt.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/cap-butt.svg,248,7272da8ade02fe754c00e3668600e8f8ffacbc98ea2b9261ab7100742efc5a89
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/cap-round.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/cap-round.svg,272,626805462937d5600752234cfb527115c34545b9dc2a7373062cfd371c57980d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/cap-square.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/cap-square.svg,251,15c8e886023ded8df8bfc38a8e450029c362b01839df21461ef539b6554a6456
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/check-circle.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/check-circle.svg,290,72b8c9b0e9a759ac71849820918138e5e75cb1d1c29a995aea935b60db415af0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/check.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/check.svg,198,0176c734ff114aeaf4d4e5368e9c21b29f33cfe9d7c48ca4faa379948e8621e9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/chevron-down.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/chevron-down.svg,236,883ff67b9e786d2706324ed70db08fc838d8cfbe9146b959799983a6d0ea4d94
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/chevron-left.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/chevron-left.svg,192,7193fe854c1fbf877e5ebe0f3888002e46fc495a8d1c63784bf2a565e2d7f452
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/chevron-right.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/chevron-right.svg,236,013acff8fef9dc69bdcc8b31da312e9db5740456f830f388bd9bf49d810b5872
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/chevron-up.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/chevron-up.svg,210,5534d7d15f66f0c123a5a4ef67114fc75081fd20f22e66f6ac8af8d8aaa273e2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/close-path.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/close-path.svg,388,e99474962eefdd1560a31725e7f425d40b0567b56083c52bd5e89cc14ef0506e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/close.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/close.svg,206,e99a07cb5cdad96ca597ba0f1164ba3f7bbb0666ffd1805b900e601a57d5f348
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/column-add.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/column-add.svg,298,339d81e42c5e76935078c1d002b21196e35d7a29e6194282fae77be57b2ec3d7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/columns.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/columns.svg,268,3293986d2781ebc868db09f78ef93ffc55769daf634136acd9ffe759f302744d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/comment.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/comment.svg,336,c359360d4f1a2561c26cf8efa3146bb5c8a5da3eadf61bf78bc9db74d66e63e0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/component.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/component.svg,448,00d4f05ed1e33dcc3da4b9c9ba7a4b53b478974b458fa2d106e99833fdd067e9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/copy.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/copy.svg,585,a0c7ea493de8c328809f14e6e7afbd9b37a017136a99dd49d3306d667eaaef18
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/corners.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/corners.svg,310,8cc06d36fc9c5fb8265e6fb7be3f451ddfbe5dee537eab9923af150352af8c18
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/crop.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/crop.svg,274,6c0134c59ea6a20bafed5df13cd6d661573b24c699e5e48bc9558f9fd316860d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/distribute-x.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/distribute-x.svg,274,2adc80d600db63e71ce1617e2bd99ef332d0290928af1f4ec4df368fae85b2b6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/distribute-y.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/distribute-y.svg,274,399de720ad243218c05b7a7757255172147e6e8a0a089c2cf6a0433894bbbe36
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/download.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/download.svg,354,86c6ef64816bfbbfb9e9378ab091a4168f5f0a6e4c6a07afe91da2e891bef0c6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/exclude.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/exclude.svg,274,496d72cf0004af288cce632c84f7197b8e587fa0602f4c5c36ccd739963fe5b7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/external.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/external.svg,444,bf1dd129ea0a8f590755acb325b2c9338797c128df314da60aaa9f9a38217a49
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/eye-off.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/eye-off.svg,349,489e67927d5e7f4474cb0b6516af0377f762cc28451300d3576877954927323c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/eye.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/eye.svg,324,37de8d5bc05f6731be6b4a8fb3dad21d75dd0ff86b642c353c0d7e9f32bdbcd5
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/eyedropper.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/eyedropper.svg,365,081fe6cba15bd679eb02713fb0f5dedbadea45b3c72ba3f63311f6b686da2fbb
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/file.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/file.svg,564,df30bac096a4220cd7047c2b0a1cace6d1e60edb095fd140495c313d727a2efc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/files.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/files.svg,694,9309646e6ab0f1f8817eb9b07c4de526477fff24cc5aa58e9a04efe229fc1ea9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fit.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fit.svg,310,9f49198c0bb046c564c1a1ea3cefa5a40e52d4c9f7ff53633b6ff8b6fd7c054b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/flip-x.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/flip-x.svg,255,405e385cdb05af37323fc18f513112c7941503832fd900aa156a228fa37d361b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/flip-y.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/flip-y.svg,250,5ce17e1c2f08dc11f6bdfaa517ba9595f62c672984529cd3b517ad56c9ff5b14
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/folder-open.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/folder-open.svg,695,59bb5c7ffa806ed87a276256f596d9731a19cf0486936179998350dba5ee0be7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/folder.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/folder.svg,576,581078f443a31b00f3a04e85a4d43bdeaaff50a4e7909a246e691e3554c757af
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/frame.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/frame.svg,246,c5f9e0e77c23adce75a3da1a751c08d922563f0096abe7f19f1237dd04aaa7a9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fx-back.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fx-back.svg,300,207fb9f419308229b22237de39a01e02b0a6015ba1fe1f7211d55a31a0e50a9e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fx-blur.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fx-blur.svg,331,ff0067d1258a9b4fb1670bd5565559263419583b59e846ff8e18b211567e0ccc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fx-drop.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fx-drop.svg,290,80d8b724abfff20dd311d6c8b1587dab2cb0730c492c38122d782824f5b61f75
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fx-inner.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fx-inner.svg,257,842036cc613442c0c054c0edcafb7b52b6600dff1586dac3f1a672755ccf5a80
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fx-noise.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fx-noise.svg,322,e09b8574e672835a781fa2ff97fa0dc02d963b90ca1c9b4586803ef87bf1e3d0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/fx-texture.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/fx-texture.svg,375,3592f1ec4cff665566bea4623da9ecbf6ac0c847009daba33ba67838298f7d52
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/gap-y.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/gap-y.svg,226,82470d5c98dc44706a5b7502c60e62dbaedcf340953d10fc31ce0342d897c3f1
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/gap.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/gap.svg,226,1bf37a99dd2034f0a38521c1e690c58fc56b192a3d8d345f6108c8c600cb349a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/glass.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/glass.svg,286,8833385fc2609c9fcfade6f68db997bce2b67b0e0475229e2b172bec045d163f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/grid.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/grid.svg,315,d25d898ecb7b9594b842de1d2602ba8993c71f1eee35d20691ea967f2b8f0120
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/group.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/group.svg,431,988daaa29e1fe4195b2cb7605ddc4380d623a256496683b6abe5019fe785227e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/hand.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/hand.svg,469,ade84bbed5369e2e8967e63a34d789ae497cf141490f3d7a2d9f508798b5a1ac
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/handles-angle.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/handles-angle.svg,355,e23c5e7241ba940f8e620b4548daf2d6505d5ef367edc7ab8997a38f1e45e048
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/handles-even.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/handles-even.svg,361,a43b932cff141c048b8459b228b993690f964261539d86c0a3383580c89e1a59
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/handles-free.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/handles-free.svg,327,f6bcfea58f9c0d81d5cad382696bf7a5485d5de2f3e9b85e917f1654ec834532
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/image.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/image.svg,470,b22b57fcec94a5d809bca6f87ac59283bf2f7cdee45901de2bcbe689d9f943dd
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/info.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/info.svg,281,652c5ac5b18bcc214aa1173539dd7c4f9073be4fe3c05b95ef7e9d7d6a57d738
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/instance.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/instance.svg,232,532d13f52e992df3071af36efa87be32151ca8802642ede724b87fadfca1a8b9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/intersect.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/intersect.svg,463,48344d4cab59818952e22d8d56a6764e2f892f1172581d2d80603a5fec858604
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/italic.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/italic.svg,220,7271993b8bb97970339e749b553a5b99d7d37dae47d6c3a857dffd7c60691a9c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/join-bevel.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/join-bevel.svg,257,c3392beb68830b064833837c73ce2bf4a6c681ed9472c6b29fa269c420165a38
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/join-miter.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/join-miter.svg,253,c11efaa02a7ea3e8eb35facf872686cc81c9a29c454547d1eb09c0d1af7856a3
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/join-round.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/join-round.svg,243,2d1513682cd3a9d1d83df811a9affb93e10f08908ca532b993fcad5e1d20d182
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/join.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/join.svg,319,e187609bd269e00c4f6b98e599600be9cb1e2727674e60be16bdee203fdf5711
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/key-add.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/key-add.svg,211,8525291966c81ce7f1082e0a08f18bb84fd2d57de25814c6b245939cad8eeaf2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/key-full.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/key-full.svg,230,af90eb13be0b0a1ed790a76365995f016a6a7a008eb277a9d53bb1838ae807e7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/key.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/key.svg,222,7046dd51b6766d3a7c39666d5f7558a1cc6c6e3dcd4676f53eccaa813bd09c7d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/keyboard.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/keyboard.svg,574,4388b9ac5ea221a3e6ee2fafc4692fe0f974f68b9830e07db1f899e599cb8347
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/kind-boolean.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/kind-boolean.svg,256,1a9793f5edbe83b3396e2ab96879a7c35ca7c99a4b109d0a32e8bf09c506c77f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/kind-color.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/kind-color.svg,275,e79ddbb07bb21e5266875f15055642490eab16ba9a99d5d3c1d3d3a9a80f1b8a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/kind-number.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/kind-number.svg,224,ad52d5219c0e1e4adcf86709757c618f0cc58786f417d4a8a2f04d8e3df93474
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/laptop.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/laptop.svg,385,0561fde428b0e176f3575b883f23177d1e6c434a997529dcc230acdb902e54a0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/layers.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/layers.svg,254,caf0d552885ac0a83c77921b8111f9bdb406a771d11969aeccb6ec6e5727574b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/layout-off.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/layout-off.svg,272,ee0ed757ebd9b51eccc84dbf441d304ddfee641380d0d47e17b599ca31a503d4
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/layout-x.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/layout-x.svg,285,85647015cd9dec89dbfc5de2fd371ef9eafea7423bc9b440b9d7df36182d073a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/layout-y.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/layout-y.svg,285,e4e35d224160be1874c0b7bdf98f167b48ee7b92808ee67d96989faa1d3130f9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/letter-spacing.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/letter-spacing.svg,272,e69937bcf4667c5fb7f44dc4ec89a98219e87496942253cff2ed110d5f3e94fb
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/line-dash.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/line-dash.svg,224,9b06a3cf723dc41b2e5e93d2b6c9e637c3d85b08452a3bfff0583af29b54ccb0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/line-dot.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/line-dot.svg,247,526b1adfee11fd8d5147a477dd19dea5b434f24cf1dc8b57b80ea5995a383479
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/line-height.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/line-height.svg,298,30d1fc320412f38d4bbe0b67f5c7c9438404535a47d8af60776d63f7b6a5adde
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/line-solid.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/line-solid.svg,209,3895c06b1498a1667069830f5df6be5af89459fb876e88307672d0c2aad693fc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/line.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/line.svg,190,7fe4c0a84c4300a3dbccee16d55099fde961b3058876b48af204f6d877d712aa
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/link.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/link.svg,407,e2de0103d740146292711c245c79840bafa6858047e79a9b81159cfe875ce762
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/list-numbers.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/list-numbers.svg,322,acf31124bf5bdcaf39509fefb47b5a20490487e28a947061ac20ef9efcdd47dd
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/list.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/list.svg,301,feb3f8c1500644d2260d4f0417d4b942b4abfc453c415142293a2607dda9af14
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/lock.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/lock.svg,272,2515c6e8b8e489bba959213648fe52527dd8509d30a32bfff5388b79fb6ed454
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/loop.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/loop.svg,287,3b9e29f64aa93f4fcbaf97846975544b0124d963893b6634c7fde00cf6ed88b2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/magnet.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/magnet.svg,234,b120f20c60aaf4503a98580f843a45dbb07efec5a50b840b5954601ef7b3e620
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/mark.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/mark.svg,198,942bc01dc00d8cc5d845933526e4f7f568dbbb5806e096753b9e4c9a212396bc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/mask.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/mask.svg,252,bb5ac86b6b4bd17ca8035fe79266e4641be16f98f12f1dee20138dd0d6c011d9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/minus.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/minus.svg,192,7ff94ba8633f6a39536797a0787cba903f63a4b5e288887897fc0412474c5186
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/mode-animate.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/mode-animate.svg,373,e97c03b04b7e494c5da870e10b61c0ae84c8d0bc64178ce93e31a1c62d307610
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/mode-design.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/mode-design.svg,328,37fedf91e30705f0cfe98912c6c4ec3eb1a4d6fc773eb0f7699cbbe2eee1b50d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/mode-site.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/mode-site.svg,358,7ef4e7c24ec876ed6b3f9651f3e30e6837d6d777821bdbc63ce1a17d6ba7145a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/more.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/more.svg,310,22b6e8ebb8b1828eb0f62f2dbd28f6fddf67ab4408696cfb926f739c1070fadc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/opacity.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/opacity.svg,294,d555b42a8e8940e0a095ead276201b771ec9aaa384fd5f6a9993c25d9d6dc7ae
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/pad-x.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/pad-x.svg,262,04c5004992398db66893a647da25d6c1c12ad0131d4807253656208f7bb57984
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/pad-y.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/pad-y.svg,262,9d1793c97e1a51ea5d916c60831750def6c6e154c109c7b98866f4efe072dfac
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/page.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/page.svg,361,492ac9a382667649d0016d92a1a1314926d28931c106c9bb54f87e6ba84859e4
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/paragraph.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/paragraph.svg,325,bfeeaf0099ebbe3231061b2c19009b729b0d2433f35119196356b4fa6d0427a6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/pause.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/pause.svg,353,96bea66142683228048642de2cb1bae7c52de356849447c2df6965d160bd8344
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/pen.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/pen.svg,301,ca1a4a528bb1897aa541b09bd853451e695d03670e7ea9210d1322df2543f101
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/pencil.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/pencil.svg,298,8ea828371247f190e490567d2a66d6c627c4b2c03e792ac829ceb57d214973ca
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/phone.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/phone.svg,261,78188858c05c6c5b1e58fcd7de5c5e99113dbdd927ecc1203639d25ccecdee64
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/pixels.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/pixels.svg,304,16f9fc9c706170d11b14f9bbbfd9326c14f0bf5abbbcfc8f233ac2fc6e4ca21f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/play.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/play.svg,176,d2f4d3a3ca741d7ce583a3230c8b21207b89d06ff04615ffaf515f0d78310833
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/plus.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/plus.svg,196,95e2d98628c0829a95ca1742623bbd6f8c5935462db4497c0f0ab94961279b58
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/polygon.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/polygon.svg,212,0b50f6175eec752821bc58626bb4659e3fbbd0a14d4a610c1d3807e791b62ffc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/post.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/post.svg,281,592626ef7fc5cb7928763c3282e5f47de88b8a7278452a227e51a23c9448598a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/radius.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/radius.svg,204,78197dd6edf9491c445ac4f760ac433a240b8ec98d9a935ebfa00f11dd4c5f10
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/record.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/record.svg,256,c12bd5a2fed611b1398ea9f6d47d2f84a5ebc6e5c8b4f27927b239ed1c4ca4f8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/redo.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/redo.svg,239,735f28bf8771cf8e21f70a1831ee96151db58b66da97c449327bfc3e0c2e5f9a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/rest.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/rest.svg,324,791f1f1b86fc488a176fed4df512f948859e451cbaef4bfb8b3e852e854dae1f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/retry.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/retry.svg,288,ff3c76b9d48b3ce37892c8cd146308d1d01b1ecca7f169dc25b9e5da64bf8748
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/rotate.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/rotate.svg,221,3ff6455b557153fc64132d6beb776a96e26c1f68d5215cfdd87760a9b213e3d9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/ruler.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/ruler.svg,300,ad906f6741cead53f6eaa2625a27a23d4e44499a95a741067e31873ce6139b7e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/s-appearance.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/s-appearance.svg,246,98e0fd9dd86aa367fc32ac56bf81f459f96cfb7405a651b5960ef509a6a43ffc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/scale.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/scale.svg,232,0aae507078876809cd1017ccb947336f933446112bee1335d79f5ec8ccb2caf2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/scissors.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/scissors.svg,311,e7079bf03f4b963ccfe3b7e4d1a187e7c57efc9c16a2f7758027b55c3ea57cd8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/search.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/search.svg,224,ebce98af9ba1e7a23061d6c379ca43591cdd93709916e4dd2b470dc8c8fa6936
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/select-same.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/select-same.svg,307,a0ec2c8e1f354e866e8e30f3e15c19d01b0fc8c5e8c1bbaca406dad00b13dcb3
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/send.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/send.svg,218,69d579c4436d6a17cc7bd21ee55c860f8c1fbedd5b2fb849725369c1f92f9145
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/shuffle.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/shuffle.svg,417,5946ae6dda950c55222eebfe55ced4c1f076295c2ba4d038d802e8b9fe2b5cdc
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/sidebar-left.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/sidebar-left.svg,238,3da9248024e882373389db9bc25294cf799c02836a79ece4360a239af7e0db01
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/sidebar-right.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/sidebar-right.svg,239,ff46d586a47657990dac40b09f3b4369321452529ac3e61281c228ab01083872
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/sides.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/sides.svg,258,5ca4df58fc1b951cf3514b8ccc550d6c974cd4eaa2e1899caeaa20386d22afca
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/slide.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/slide.svg,261,f2f9f5cd150f619e7648d4d4793233f52a665ef4b793a60c943bfb967715df4e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/sliders.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/sliders.svg,280,c96bbdd8e102b11d546e3be615c989e448fd65c5357f4363bb120334dff47d1d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/smooth.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/smooth.svg,257,b8bc9c7f0cdab755317c22fde2997501cb0cb71d711348d6c39668ef549ba638
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/st-box.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/st-box.svg,225,89f2696bf6edf275ef2436b247b6718cb35795e413352f307afa755c85aabcca
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/st-ellipse.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/st-ellipse.svg,216,6fe2881bc5c2bb4c75a77dfc1729a95597fe1807b52d5c0e513847d4cbae51dd
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/st-select.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/st-select.svg,212,874acdfae034e3a8e9f8d59baa780ab243343060d32d1a98d301b883c28bddad
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/st-text.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/st-text.svg,210,743a8e5177e45b777ffae2c5302c416ba06fa88f54027c8dfbae241e4bf3fcae
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/st-undo.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/st-undo.svg,225,315bbf6d7e699632ee92bd7a2abc168199e45fae07ddbf7ceb80c68db0e32f0f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/star.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/star.svg,280,cca65ea9556df5a9d839955a235f9b63fa117456ec733c3be699aab91dfdfc47
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/story.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/story.svg,244,8158d4a3a52238bab520fc8c3bf0eebd5eae6cd0b239e86507f04c0a7bcf2261
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/subtract.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/subtract.svg,373,bd07bc54046830cc8993a1af581e6c9c437cf12edfbc64508f9903a4d876d0f5
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/sun.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/sun.svg,303,d984caa9344cc26adedf70b511a6f82d75c52713d72c1ad7c7caf3b32a3fb448
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/swap.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/swap.svg,257,fbaecf782b04dbf111bcad06e8506326024d3851630981a6d2378475b7069900
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/tablet.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/tablet.svg,245,4a023dfd6c40544b96c429cd212dfe4ed879c5f93bc72a2798ef2cb787385734
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-bottom.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-bottom.svg,251,b45dd4e781678ee802ee6c2cff6370ef50aaa436f864153f4d56d8c29d6ad9cf
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-center.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-center.svg,231,981112c73ec7e2232484ecb0c80780f5d49ddf9cb7df48364a80c7bd3a869add
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-justify.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-justify.svg,227,66000d67d4c00cd45b9517b03428661a30f1c95161f23d24fd8048ef084d649d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-left.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-left.svg,227,8a6c55e77c0b048b0e1609ce7819ec9fd2c8fb0f9a6d77e16717ce13141cf05b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-ltr.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-ltr.svg,272,1211a167b686c9dad5663426673b4b9fdffbab8ab9650e74d7b5fb1e743a1208
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-middle.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-middle.svg,330,cc4de7ba755086d3d5416240e84f7fdde4a5b904b0e86d839f394aa301077f07
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-right.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-right.svg,228,84bd770a6020e8ac824ba3408949ba9d9f2f2793ea4c062abf7be853074c5c7f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-rtl.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-rtl.svg,270,dec2ac8877ecd90c146c73a153d8ece93f7420aa1f48b258357987ca9ffa3e6e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-top.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-top.svg,249,d4995a84e211d8220b2617113f4022b6512d8894f77ba13c4c16e3639099d228
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/text-way.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/text-way.svg,314,6335a741f3c8045ffff21e6ee673ee1fd1e9ab7c184af17d252ff7be7388138b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/tidy.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/tidy.svg,376,4d51ff9cc0b74c8462193828a86f7630b9aee7f2f583d49f0a54053b3b56711a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/trash.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/trash.svg,728,4f307101c112b116aaaaf99aa287376195b0c8bdf9da4da15a0eaf5206f72105
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/turn-right.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/turn-right.svg,321,5a03b7498e28ee0a6c2a11b4a7e39ff02f74da3c350165bf5994a453d7cf64a1
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/turn.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/turn.svg,238,44ac19ecbcfd1d372c34aecf95f5524364c8127ac40d4c19d4cdfb1a4e9b8e3e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/ungroup.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/ungroup.svg,377,a99b8018baa7c1fe013689ed6390a1b4ce087773a8605e311caec762fe68d3ae
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/union.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/union.svg,383,7ad5781bbc4ad1f06e067846451cb0a20c2ab3ef4975cda2d4191b1b65db6fda
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/unlink.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/unlink.svg,344,68f2eedaaac62de596b17b3c0caebf7a7ef85411d93e3a600840af74366f7f9a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/unlock.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/unlock.svg,278,c8b50db0f7950778799d03b08853caf01862cf7c76ad707d0a4278dafa90876c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/variable.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/variable.svg,282,bf4c2aaba40a91342951deaea80197f94dbb7bfad324902836d59cbc8174af9f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/variants.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/variants.svg,272,fe23fdbe1ebb4e1c9f720bf163c73ea942ca95ddff2ed324ea47d4467ba864b1
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/vector.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/vector.svg,324,0b61a7bdb53d13a5677b930f14cce3eeefa6ad2b21428378699aa40fecbf7197
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/weight.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/weight.svg,248,c94d6540888faf2c03e630b015c5552791c4f99e1e0c07a04e0f45832641ba65
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/win-close.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/win-close.svg,407,0cea9e114a7271ebb87c45bab16a90655152812b04bf7fdf30701f147c9e2b5f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/win-max.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/win-max.svg,521,427f64088e8eb1afa5f9ab10b6ee209f772b7296809b03971fda489c7a9cb240
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/win-min.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/win-min.svg,277,8067292051472896a4211e2acce152d42a86d0f7e4d699d04c196583e9e1e035
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/icons/wrap.svg,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/icons/wrap.svg,242,145f6c0cf6143c66cabfa955a2628c16a2be88aa1db80f047f5cfc864c437f68
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/licenses/THIRD-PARTY.txt,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/licenses/THIRD-PARTY.txt,870984,b35dcf1bfc89f3b0afa1a591954f7c6a5dd8524d5b562308b7a7c9f0710a8e5e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/licenses/accesskit-chromium-BSD.txt,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/licenses/accesskit-chromium-BSD.txt,1559,845022e0c1db1abb41a6ba4cd3c4b674ec290f3359d9d3c78ae558d4c0ed9308
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/licenses/geist-OFL.txt,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/licenses/geist-OFL.txt,4368,930853ee1daa68554d9e35c8a9175affb74f699fad9a5da6ee5ebe76379d9137
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/licenses/hugeicons-MIT.txt,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/licenses/hugeicons-MIT.txt,1066,1658d8213209df7b9b86dfc05d724ede48d00dbc27abc15976ec7adec9601cde
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/assets/licenses/zig-MIT.txt,vouy-design-0.4.0-source-only/vo.uy-design/app/assets/licenses/zig-MIT.txt,1080,5c537d6853e005298a285d508cff9ac7192cea23576c840d485b2b586a7ff177
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/build.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/build.rs,1061,e6207478578fb12a16f0b24fe21aa1386d94483e3ad3969f6831a6ad194abca2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/assets.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/assets.rs,1358,fc7eee75fac0875ebd522ccb7b41c9cad0c4fe439ede683949bdb23ac0fc0add
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/box_marks.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/box_marks.rs,11601,9ed81bc71f9b82901d5a61a7c35eae9cd5095f6588a04549f65d145dab7dbc84
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/comments.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/comments.rs,19690,d29a56ffd5bdf4ab224370f9879a3f412655a4de0a0f95e41b1200ef1bd29428
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/crop.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/crop.rs,15071,4eadbcdf56127088e8afab181209d32fa4e358cf1ea2ee40af682365981f513d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/fine.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/fine.rs,31473,ef1c0742d82ef45f3071886210fd1247f4e38efd66a666cff9b9a4a302fbe203
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/fx_marks.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/fx_marks.rs,9520,880c91a3113501054e024b16110b8d586bae2734584cf5c0d38ffe2413b114ce
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/input.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/input.rs,20955,4d3fa11f035d3ea18fdb0e88f98774e536b8485c381a67b762dee8e36763e495
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/links.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/links.rs,12686,4ac69ead38cf7cceb23acec50994d963b347c2297505b61bdb1a90baea805a97
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/marks.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/marks.rs,16164,7094e509c7251a872e8b4ad452363690d837f11a70694aedbceb8923267989ed
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/mod.rs,12471,414b981093afe40b79f57e7069428e63948897de2879481242ba8dc5f79ab72b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/points.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/points.rs,22028,c7247c3315aaffd1539527189d0222fa40f43c0f9e4f63a73b399d6323641294
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/present.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/present.rs,27441,c38a311d78ed51f72ee75abcb2e9dfeebc8366287abbf21fc80568b30137203b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/rulers.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/rulers.rs,15741,b9b174ff1a5aed3ca84c57f225df28387e9647b95e8b9322844394efa2b29857
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/text_layer.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/text_layer.rs,7127,54cf05b1e9bb9ba344b6aaac071e4880bfd39f18f43ee9c6057e29a188426dd5
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/tiles.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/tiles.rs,8374,0e56870517d44d15b91168902bbbc6a5358828f87d6acca0f7f63b9d62f21a64
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/variants.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/variants.rs,6917,d027ca9b8cdda2afe5873fe4fbfedf6633dc2bea08721feb5cb7f504d51e45a9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/canvas/view.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/canvas/view.rs,5887,f4e2c092bb0cb67b28204529364e1e4f3bbcd0036e5829710d0946ba83b240d0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/commands.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/commands.rs,24234,9c19758a64226be2291dbcebd0082acbe55b8a365d561cff62d6cccc6f518de6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/documents.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/documents.rs,51330,7e3ab43b50718bbd5e9ae2eba34bc8e3830a794de3bbf183132378cde7cdf9a6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/arrows.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/arrows.rs,7781,80e7013df2f1a39f23ec498672cbf90793209ff0a3a56de9dad11cc33a0f9745
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/colors.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/colors.rs,9515,8e39a1e23ec266f31d57dc986726f902576e34a4108a086348a7f2596e1a0d0a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/compare.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/compare.rs,25529,055f26ce48efff37e72ae5f77f235c3a8075f106c95011432e591e34542330d9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/cutout.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/cutout.rs,2412,6422620da6eaea5df5d4b84b9686d9c37718498cdafc03f5ce7db5b34fac1ae9
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/data.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/data.rs,18213,e9a5de1bcb0879934e1fa6c9f524217f87b694286ce5329e4072e05a0297cbaa
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/dropper.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/dropper.rs,6074,69907615e6cc2eb3225c9906711e4479e02e81462f6b18f90adc99947fc217db
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/history.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/history.rs,10080,8fffbad0e620b4b5c8fa981c96f3009eb0d09e9040f3de5bfad4a8f999b43d86
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/live.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/live.rs,9418,8c9f6b0a931a89f6c4b04179fecb9661bfef1bef406e8f74f624c99c8971e8d8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/mod.rs,8261,8b92f3ac4a7292afe82a64a960e1676f3fed5b9905a3e3745353bb1cf90b128d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/plugins.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/plugins.rs,7062,4cd7ee6419ca67c076fce8368db8ff0e8f6af81795030152dc451a69374464ff
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/proposal.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/proposal.rs,25718,421f5a244864f8e0170c24d5cb1d7fe8608034490a9b93521429a70ce2d4c8e8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/recreate.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/recreate.rs,20125,0f25ac7c45934949e0788a6f19e87a43239db3057d1d0d45f686db42b91d3af8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/repeat.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/repeat.rs,8719,6bda8f8c6cf30b26f260ab0835237b4dd27f6bbef45a8fc1e496269bd661dd10
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/tokens.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/tokens.rs,13010,3e07919f197523278e3af9f2c7a1514c2592af335b791221096f0e944e938ff3
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/extra/vision.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/extra/vision.rs,4389,d680c80f6ed658f5ae2d53bc203b4fe11d8bb4e99b1fe98b4c4f19c609728698
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/figma/folder.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/figma/folder.rs,11959,aec942cff6fe075cc4533af185eb7283034bed90b6f78b1bec903fcab0d3dd50
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/figma/html.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/figma/html.rs,15196,4cef9beb800e8dbbfd52d2e9c010bc61007f6d5cd38c85fad34ab6d649bd0599
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/figma/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/figma/mod.rs,114,a9f5a2dfadbbc17b533a5c11e55f8cd53b9dc48d267746fab4bf06cf0c0e31b6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/figma/paste.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/figma/paste.rs,4513,d3955800594fbfe29fc23d0196c31c15c15a02d1089b260d83ce0aabf0ee4d7f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/keymap.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/keymap.rs,4482,da6c414e1666a8aab1a9a2680a2bca377f75f667966879c4d434b7a616c1dc88
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/main.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/main.rs,11961,80c71564ca563e2ec281ecd31791ac0e58d76021ef67f8d259ac60312dd66de3
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/memory.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/memory.rs,2533,9a47814afe4cebec0d9daa6e559dd2253d51949adbee72e158776a3fcdefde5c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/modes.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/modes.rs,3225,bee120132095b9f0452c3a286eb97c70537e9f50f47bd5ef8fa01211ac9511b0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/ease.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/ease.rs,6791,a07430720f690919c834280813d98d548b83ae5b35e7889243e831c34691ba5b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/mod.rs,14807,92ebeb8d589d494f881749bf821bc5f7267d5f4beb3e784ce436ed3c9a56510e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/panel.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/panel.rs,21160,1f9b98add47b067e8a069a825b24e03d3e4c9018b04b70784995bb25f31025d1
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/path.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/path.rs,3437,486d1f52706d5d66347c4e30d690bd8ef782a3037aa82ce6084cded0ddc8521d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/presets.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/presets.rs,12330,ec0b8c66c82f0adddf9155f0c203d58d43dc1eb2342b23d71053d4ec22d971ef
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/save.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/save.rs,16705,19c1162e2371e9bf44bf26cc3aa94b8a4c963b72acb7cb6a3c037aac858a718a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/motion/timeline.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/motion/timeline.rs,37759,e09966872a4addde15aac91d8f8cd06eaad22a5dd2edc81514fae784dca81e02
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/dialogs.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/dialogs.rs,31273,b37fba1501e64221741df5ee824f18c6a753b81ace2cecd81eb6563fb018cb02
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/menus.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/menus.rs,25278,8fe318bad98a1ae57f2e82542998d4cb72bb4b0608c54a748a06a2f09a7ccc50
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/mod.rs,201,4e15b8060253dd6baf62c95dffcbd3e1df398828f59bfaf3f61ad78c6e268357
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/notes.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/notes.rs,4211,72c565205e735197d2663410b4d58c96a8cde9facebd9ad4bb7dafb0f430a26a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/palette.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/palette.rs,15253,a9e755edf0c17d767dce94dccb76b0f8f043fbb478179415b89edd52cf99d54f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/picker.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/picker.rs,38324,0bf2213963e376869441d61b0a86d2200c5d079edb0bcd76bb4a4dd2ab2a7a5c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/prototype.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/prototype.rs,15973,a38db7fa58e4ddad90f10b94d5714becdf63de4e2faa2909161ef10132005b4c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/rename.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/rename.rs,7912,3062d87ccdcd223abe58474f85f7e868c313b80c88c69b68a75cbd072638185f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/toast.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/toast.rs,1710,cad4948a57d75240344865d3754ad7baba44320b3d4230d71c29eb55c4dc98e4
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/overlays/var_menus.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/overlays/var_menus.rs,20379,386a40d9b461b41ad71c474e73ba46efaf63449a4b5842597b270d7af3c5f506
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/keys.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/keys.rs,3463,4ea8bb63dcec8e4ea3b08aff16a03428e87077b8028a2cfc13c7f9fc503a314f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/assets.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/assets.rs,35103,e36d6e82d8fab6cd8961576a0daaa76db2721b5907d0fa7f038aaa19c34a87fb
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/blocks.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/blocks.rs,7744,da9c39e5ed58b8c1e576e106846b660965359cf0ba4e8d78240e8e3b4f6653c6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/comments.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/comments.rs,7001,ff491efefca35340c7736b87fc808e855e5c556233a7ff335f85355d0b8b5b18
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/find.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/find.rs,18973,8b216b5eac8c83ad14066fa2426268ea22086aa8f6533c207db9cd754a1d9a81
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/layers.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/layers.rs,24725,dd1e04f7a66d82a17327f1f27a218e4c55b819c8d4d52fe6568ae99f5ba7e33b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/libraries.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/libraries.rs,18553,bc17d2063be379a480d601524edc3d45d2ec855f29b5c313061cd2e15c00563f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/mod.rs,3095,683a2629b4a13116cc0fcde5c4d8bcc6d7b89752f8c95da5eea3b9dc3e37ecf5
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/review.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/review.rs,5718,21f618487a42c4868442d81c7bd9bd51555b41a4ea33ee2b018df75a335527ca
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/left/variables.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/left/variables.rs,47124,7c1949e6a3b708163301a0dbd1c9a39700e1c27eb924715236ee2a4411690cbd
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/mod.rs,5376,13563d0e62db2fbaa2dd93868beac927fda0e017c01ec7093540a397cc3520f7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/bind.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/bind.rs,22346,037861e41c1c517209fd3b7e9b542693c305a5d4068fa49a03d9d3ae69aafd25
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/add.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/add.rs,2967,a4a494511fb834e8d4d52ab32f2cc144eac6da76aa076a8c59ba9545a32a5912
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/choices.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/choices.rs,6452,54f7a303d7985e0bcaceabceee76a085a743937bb8a36498b8b267b718a04ced
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/component.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/component.rs,37759,ec1184afabf7d27a3362710b9d52b1e36f22930544b8b88af39e04d61c56f316
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/component_menus.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/component_menus.rs,22165,7e283a45d01781fae512b6496d5a20b75eb78bde9d127f38f6057aa373c7e89c
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/effects.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/effects.rs,25785,2fd910c6166f907c85ef9fab560acbf3981d073195563d2d3399bde7c1ac5b79
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/export.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/export.rs,9932,59e0b47a52f1728a73db38684ae07553d47b49fb58128b34c842c254c928665d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/glass.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/glass.rs,13936,49f783b16460388de37d963ec780e2fa481a9cf954001cb071ba00bb69297c93
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/layout.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/layout.rs,8359,fb7e0631a422f90f2d98d4b8e313ecb472c2dbfcd3581f5073deb9cc17a2b4a8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/look.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/look.rs,3327,e1b245fd68f7d706e7a55eb58d041107fd9a4fb1eae566800b47925827cd5b97
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/mod.rs,7383,d32a6f57446d998cfa576f03d0dcdb5f2a5f4493a8e5f7c24e707dee310f2bd6
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/page.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/page.rs,1653,b2471cc8e628190db2c0c621ced0cce6be26eecee74963a32f88681c6584a34b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/paint.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/paint.rs,10333,06e70a9032038d5e73d2bdad8c72d893941158794af59aae46d061078e9b0ec3
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/picture.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/picture.rs,4695,276d349e2d736fdc948a431cbc860ef0c7e6c5508068d2283d740864e80c3fde
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/position.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/position.rs,7430,664c459498e45c211189903842bf129c4910aea1bb37afd7f1153052f8d07a16
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/precise.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/precise.rs,18859,79849f1fd0a01fae307ed04cb38be38464e81ae9ad45bc51435b0ca27d8c224f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/strokes.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/strokes.rs,7846,0821ff107a810d22715048cb1aec6c3a8324c72a15df899d5aced28c33b4b067
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/styles.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/styles.rs,5122,e1578b29b0b2bf61613e9fc93388e303e74770e443f18e708bcada338dde4d59
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/design/text.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/design/text.rs,8131,a763b62f7168ee903ad2f2e810e18e7e09d42d0bef7bd80b623ab96bae447b22
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/exact.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/exact.rs,11621,ab23ba692e20dbb006b885336edb9420ee4b4bacc0c99226a431e8f677b500b8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/fx.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/fx.rs,9930,8100838ec6881d0d5835d1f24a4f1e567c90b1a9dcee4736557f9012d08db683
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/inspect.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/inspect.rs,18087,f12f8a2cfb3d4c286d1d5dcbf5ebb88549dc13da38a83dfd9481408826694720
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/mod.rs,2261,69c3dc49d444d38318e6565ccddf258a02efddcdc67eb7b55affac0c59bec09f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/props.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/props.rs,25035,f96a64f0ddf5d63fcc46d4dc3c2e154e121462db74759088fe23e3f7ffcb85a0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/actions.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/actions.rs,25088,ec828b3a5039597cca92a302e19ab0392e1fcf0339aae0f8c11717ea08ec63d8
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/curve.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/curve.rs,9790,d22cd0feb7c01e1c6f0f65383630ed09d558a9b3ab3ba6041946e599aa80648e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/flows.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/flows.rs,7505,a9b8460d87573393860eab4f88d1d6b7fe8336324d84e400b283ccf64db02b6a
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/layer.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/layer.rs,6418,fc34311f59532e306a49944052806c52e3e7d436bbdc153003fb7d6b42eee024
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/menus.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/menus.rs,19206,9ac2caba4608c6cc6cc6be7b2fda6698d88495a481f260ed0eff5f0a4db14283
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/mod.rs,12929,fbe9e9a195606dd35f68126df04367ad95fd3d5c755d2dfe7235f874e36cdbd0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/prototype/numbers.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/prototype/numbers.rs,5744,91ea079df5c8ea6d156c77bb110d5e36ab2af6ba19ab1ce3f6f8b5457c8bf268
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/relative.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/relative.rs,1809,ee18fb4e5bae6e2ce1442c9ca66f0de3ae709b6e3474a5ca943a9dc3835f555f
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/panels/right/values.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/panels/right/values.rs,18955,0855adbb779e1c5e30a576232ff0abf8dd985183f8a5230ac36a70a6447ad620
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/shell/bar.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/shell/bar.rs,10026,0103e35ee0a5375bcf9b998207931102a60815f520d7b3cf48e6a4485a8b4992
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/shell/dock.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/shell/dock.rs,6727,5818f5c9dcc75415b1d7a834bec986b418d7050c729b898feda55b01db30ae44
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/shell/header.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/shell/header.rs,13336,bdfc60e03f626e78406bc470aef3f75c71322bf17b1106035db37b0e58c142d3
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/shell/home.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/shell/home.rs,17935,b3559cb532587cfbe3173b3e282622586cfe82a911e9065a78f3c990ab411aa2
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/shell/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/shell/mod.rs,7273,cb9c6ed88c9c2523d5c9b5a6149f8b2453ab2af411a1be9491186396081e9b93
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/shell/templates.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/shell/templates.rs,2537,91a4313db6aa78fa961bbf8c2dd3e69b4b47df5bd0adea3ddb970394c743a27b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/site/entries.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/site/entries.rs,21108,9f8ef425cd5c9c06b75c4f9dfb00af9e18051b6b75d11d8acdc61fa922c132e4
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/site/make.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/site/make.rs,9447,22f95331473f0b9619e8aebd05cd14f94b12a09297a2328be6e8a7ef80f5af7e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/site/menus.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/site/menus.rs,10655,5d966853b86137d1ffe04329504d1d38d5954710d5765195ed42e0390b3a657d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/site/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/site/mod.rs,3678,f0849ce9dc58624564c3573b5a8f6c8a20c9bed633e79bbbc54c3b2874d88bc5
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/site/panel.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/site/panel.rs,29964,75c43c6a0c50fceaf47619fdc05e8098f41d608c7a0994c18a28065c387605f0
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/site/publish.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/site/publish.rs,4782,346898b4fd71f20b8e183bacc9379149e74357a35f2142f340ae4c10c7cdf81d
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/theme.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/theme.rs,5568,fc43ecc4b2333ac25f9157b8ff63ed74de6a547d75401bb4195eb3f345605932
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/thumbs.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/thumbs.rs,4433,0eba34e5e072eebd47d6e33162e533f91c6c4ea50747e9f3172f3b03e2e7166e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/controls.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/controls.rs,12606,08a75d718fa077ab7aaa72da6875b0a4f811fbf759fafa7a66713513380ca278
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/dial.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/dial.rs,2963,5e8f6b83e12dce2a2146694a9b583c0ec2e494953e6ed2252f264196790c7ca7
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/field.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/field.rs,32140,43ccbc56a6620a326a826dc195376075304c17413de5f2b29ff89cd9b41d9f89
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/fold.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/fold.rs,3921,65bc9b314ad45f38de4ddc890559df6210ca6c7fcc32f26766172ff981b85d0b
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/mod.rs,2558,b124ed6b944399c3c080b7585424ff809393b709efa78fecbdf63f529b2731ac
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/popover.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/popover.rs,10894,ab249c8dd7abeba31e7ef2ec4fc498a3540fa1755da9c17b1a1440ba71181b87
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/pull.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/pull.rs,4272,13f4db309be7a532b0f91def8491f8b0fcb99279fa5eaa51f7b5a7b24c662a2e
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/ui/slider.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/ui/slider.rs,3973,ab1cd9b83e39b9fc7b57a08c3562db0cd10f68e0d402f5b9bf711ae0432791f5
vouy-design-0.4.0-source-only.zip,vo.uy-design/app/src/workspace.rs,vouy-design-0.4.0-source-only/vo.uy-design/app/src/workspace.rs,44589,136679d869bc4839bcf11ba6aca0163cf84854f6ffa6b9dd24690f7a31769aa9
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/Cargo.toml,784,4a7d18cae114ddc0d725a0e1c955bad82b87e9218e745496d5f95f7fe349cf62
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/adopt.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/adopt.rs,16181,209b0e0b3b573d76b260fbd8230a80237d2c65f48cdfb758803cc8c4ba738d62
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/about-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/about-page.txt,5304,960d6044d8023b0400a730007fd6ae23d151c66e10ba7a85098d31025a992898
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/account-flow.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/account-flow.txt,196,8f37e1e44d989e85a5ba7a5bef92e569b8c4ecb9ddf4d191888b59813d710bb6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/account-menu.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/account-menu.txt,1239,a178623da1692011bbd57c61b57bcbfa1c0002fd0790dd10c7aa38f4551d3f16
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/activity.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/activity.txt,581,91eee75a2760e859d052eb55491432a77e8305911041f6da8fcd4146fca0fcc0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/agency-site.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/agency-site.txt,4890,7a28cede09d1bfad5f227f427121093937e1f40aadf7db405351e54ffec3d25c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/app-bar.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/app-bar.txt,360,d8a80221da30305b2cf3811c12901e8193efbe23e974509a3cc78180a43d2e90
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/article-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/article-page.txt,2734,7dff6c96388c20fb9a017480b388af309747d0a204f907277b6942677923f9d1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/article.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/article.txt,1114,2d9484d9c96942baf7a8e8731887e59329df37400fb726d248fd8f2c8eafa104
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/banner.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/banner.txt,244,336bdc7ef847d114e8a268742d0d3588a6edc5913e25d7ae2872b39601874679
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/bento.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/bento.txt,1780,4cdc548e6b5e62cabfcba447dac4b20935e17ff4923c12dc035fe5d63eff7a71
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/blog-grid.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/blog-grid.txt,881,e40ee4d7d395cfefebb926992336102f273143f3a01cb445d393c47f45265048
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/blog-home.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/blog-home.txt,3473,2aceb1f64627d6f4422bd7324f66f61e6d7632aaa6038998d07b45f9626c11db
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/blog-list.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/blog-list.txt,1072,e0f28db4d07ddb838b29650c535673b7de8fe8e08535f0ae88eecb3dc5834641
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/board-column.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/board-column.txt,1756,ad25477a69a9690eccc4a71d164aec865fdddf055e1f4094d8516a38d422ffaf
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/booking-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/booking-app.txt,187,3de15da914e19f9824a57c13f13bc9c760750715b408379f6a8536fa7df9e573
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/booking.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/booking.txt,1316,8b50ac81b90475f5e2e116b9fb26dc7603823c14a5a9ae3fdefb3d465c16201a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/calendar.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/calendar.txt,3430,e119383ff047664a760c8f321576d61a2415dab81c3374108dfcbbc6fbca8245
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/card.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/card.txt,775,c79a596d63aae0bf961d1b7e650b48f4a937199065e22de990e62d81a8147c5f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/careers-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/careers-page.txt,4935,0edd7ef697987aadb30c5a162246e75eb79404ba0dba312b3339850f33e52dcf
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/cart.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/cart.txt,1123,258d009edb55d5d1b22ccdcbfc605f34666a997cdcf4706133bc6367b7fb3e45
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/changelog.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/changelog.txt,1134,f7c321f10375f0adab00e2bb6e210a9a42a81b0df154bc2deacbde7c11370f49
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/chat.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/chat.txt,1504,d0f52ebf48aecb926a53403d1404ddc631c9a54b793c13510b056255fa136ca0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/code-sample.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/code-sample.txt,714,f47331e38427d01fa15513cc6819b7a9cfa6337dc1875fb916770469f734b1e4
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/coming-soon.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/coming-soon.txt,2085,036e5134fa622a173c4b70ce95d11909e71932b91fc019be4142abc1a9d2882d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/comments.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/comments.txt,1355,5bcd8c87e6f675149a66f4712661c90c67612766affee3321a2d0f23323eacc3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/compare-table.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/compare-table.txt,1723,e4fa141d1885a2b45701882e8550832d96d5e39577a389080636b6cbf5cb180d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/contact-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/contact-page.txt,3689,2e1242181bc9ec522fe1903d502cbac094854bb3d398916df631a2aa75c46c4c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/contact.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/contact.txt,933,66ec3b046645747d9c5af9f9e9b6351494d771e0b97a9c61920ae6763cea8ece
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/contacts.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/contacts.txt,1605,9dfccb36a3993e5f373523eff172282948bfb8cc2bb75331f2b3e54ea4ef0f97
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/course-site.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/course-site.txt,5546,fc17012fd7d56165634d0185003a3d637477e042602b2eaa0993c32e0b3caeae
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/cta-split.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/cta-split.txt,416,ddf1e7a8d0eb230312df17b1ad3d659313e2d3f7c4f0436376e7a793fe74978d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/cta.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/cta.txt,488,7a3f5093e270200378894c96c77d750d6010268534da4b651138f7453cf0c4a3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/dashboard.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/dashboard.txt,8315,4191648e6032b95ea98f4571a3c46566c713c6175407b1485ea721032882d66f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/developer-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/developer-page.txt,7725,5725f0b742dd65dcb99bbfda8c4c96c6bb8b944a98c7dcd50e25c495ccc6d8ed
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/dialog.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/dialog.txt,613,f60c578639ad19fe14fe9777b87f0032b93863b1a5871176d9b1d0729d24d3da
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/docs-layout.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/docs-layout.txt,1372,1f10f8e19cca7a78a1adb5833dd450c8911495753947cb0a88f0a1cda458103d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/empty.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/empty.txt,481,d9b576254b2945f345be5ae109d26fda624bb4715c4fbf24cc0841f718dd1f72
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/error-screen.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/error-screen.txt,439,79116620acd5f2163eeff65d34d1df0c537dd970c039cc85826b72bb13d54bce
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/event-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/event-page.txt,4759,9801bfe3ff563d4cf9c7c0f7ef52be1f1f3bb033ea4de5b6d5c06545e2da6000
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/event.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/event.txt,1014,58946200b675895dc7a74fb8d8aa8322488f9f968f9e5e46b7939d7dda5a301e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/faq-columns.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/faq-columns.txt,963,002e95fec59897d630ba4cb96af7c42e7d577e21d72ba8da89b4dd70eef71c7b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/faq.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/faq.txt,1532,ccc8df0ab7ee65cd845e5cad7e6dc641c7c3acc93cb6c62b4d62236ec0e0841f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/feature-left.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/feature-left.txt,552,cd03c43a6a541ea20849113ba3650970d4a18e441c0c83406ea889237a7f383b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/feature-right.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/feature-right.txt,553,f9e3bd8e6a38db1ae963adad94c58ebe17e20d156e51f57db5b28363d8f61f5e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/features-cards.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/features-cards.txt,974,71aee78b5090ae57e1baabbc6f6525426a2ee38d28d3ed6166e623f9691bc2ab
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/features.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/features.txt,1499,654557470af80e22d32b2ef0e53f7bb1b69a5d383d90ada3dd769d3e81a10abf
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/feed-post.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/feed-post.txt,740,220ea4557e8d3858b68e6bb3a4cbb4bf1a84a6b3f5b432720013410273b6919c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/files.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/files.txt,1530,90ebe41e1a802d40ec2744b7306666f6f0b257458ae8205042175d923d2b70ba
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/food-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/food-app.txt,209,034d6eee4e37e3ac2df32b7d24a1eb7e9e12759001029d220c1f75e43a2a4a76
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/footer-simple.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/footer-simple.txt,525,f0e5ea2f89234a4f0b28d35f4d9e181ad4ba90495e8c6a8356666bd88c62e17f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/footer.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/footer.txt,1314,f5ea2cf6b3607a26f571f647e3a4338f20282ddc0c5f377957f6513b67a87e77
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/form.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/form.txt,833,c3c6216b14728610f04be5589cddc975cec3df89931bd6442344a4a3e8b797c6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/gallery.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/gallery.txt,654,c8308ecade521ce03a3ad281fd4e1657e0b25f45cba7dac3bf658e6a97d219e5
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/habits.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/habits.txt,1534,2ec6c8974d3b91500115bc6cc9c8967375552bf5c399a68810dad5eceb5da2df
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/health-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/health-app.txt,190,75267ebb4e483858beeb3dc81ccf67007a1e46edeb23aaf3aaa867149f5cda7f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-app.txt,1158,4eca511fc8db774cc16a4a974797983a0c2e4c70286bb63666334b3a506a966a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-center.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-center.txt,761,385b03d5446e9102ec428738ef4cfd909d1ee2f3e162b41c49f8a575ee7713f3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-email.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-email.txt,622,c72e56289e4d5570fb0fb31929ce96bf8df3bb990261170a00a29e28bfc2c044
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-screen.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-screen.txt,2685,d41f7fb4856db1bcde2c66b7b09736035c47710edab2b9e67dd620e993c7abd2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-search.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-search.txt,754,656768bd63bd8de6b60888d84459227a55af24fe3e7b3f4071d25cbcf8c7b2fb
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-split.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-split.txt,1281,cbb1bad173661e987e1590880e5b1475d05cc8180f20d6aee2892ddb0f6a65c1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/hero-stats.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/hero-stats.txt,822,92a7c2388c19c65af1e5c31ddd407efbb8cdf3430368f18294aebd1bea8a88c8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/inbox.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/inbox.txt,1577,ba6dc41a2bf814acd608f29e2cd46346d7d70f692e739563319ffc3e01d872b3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/integrations.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/integrations.txt,2912,9812f56f0c0f2af0e446dfbb6774219fccd784d92f80c3789a7e89348031a8e2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/jobs.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/jobs.txt,777,18876a55b88aca74c5ca1192ee888bd941e5ef4a4d740e0cc4d9717b60da760f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/landing.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/landing.txt,118,5d6707ccb48ea30841df62eb4bc0caae0fb12d211adb6981a996aa02598e0313
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/link-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/link-page.txt,1324,d018b327267f0ed11cc012e234fc81f1242e47fca1f1ba73ce7391833f5bd924
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/list.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/list.txt,1601,8954bff79542a2d5e0fddc5084e6ef97c6ad65826bd1d1491d9e794a2d57a0d7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/logo-strip.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/logo-strip.txt,576,f8fdb32a22cc104d5ba85976f16d61897875dfa219771234c57129c51a819228
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/map-card.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/map-card.txt,504,5858f10e049c5d9a49cb42c2d9ccce668d5e2ff365b4efa650dc4ef5371a357a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/mod.rs,24443,d6ea05c3a4b665baa3e4bf097256486f322309a59657c14a3dcebbf264d746af
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/money-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/money-app.txt,226,9c90fcdc57bbefaf25c33e604c3b1ea568d1c2bf323ed786e2713ce562ff9b84
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/nav-centered.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/nav-centered.txt,553,da1b0369e34fcae7075e8baf1d54054570b1a7b9713a13194b9c2733ac4e161a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/nav-pill.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/nav-pill.txt,572,740ccb3ce7bd17cdcf9b87c871dde52729c5d801635ad7a8d003479c95bc2bd1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/nav.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/nav.txt,650,8f2e66192cae2cbbd7c046de2e9b5dd66128f4406c3a08263d38b990a4aca11f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/newsletter.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/newsletter.txt,396,4084da8dd27242d2dabbbbdc1b5dbf42921a901560bc4645819e9678c43ecd90
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/no-results.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/no-results.txt,433,318056b7320c95b752d152532535c9fa6cfd802b234cc01f1849a04cf90c27e9
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/not-found.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/not-found.txt,345,cf373292be391b4a99d53b4745e802131c94b931c37167b2319eaedc9ca0732e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/notifications.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/notifications.txt,1445,538b5365a1823dac96096fd92b42374495961fae67d966f9cf7dbe44dabc2e31
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/order-status.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/order-status.txt,1275,2b328f7fee7fda0415f9a1181d8bb3d46809cdaf0fe40899b0dea512e7ea7f63
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/permission.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/permission.txt,535,8773461a7d75f92c2adcc17d710aad816c5cf09e248378ecee3bfa59f10cb8f4
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/phone-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/phone-app.txt,15901,f61fe50e9dbafcd70ff880a7770a80049977bf5702a9e41f2caf4bb8825826ef
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/pitch.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/pitch.txt,5576,6bee7d985b801c0dba28a4fd0d9fef824c44260420601aab55762560b6ef8d03
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/plans-mobile.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/plans-mobile.txt,660,101aabacc11b4359c5aeed40cba8ec0a0996a9884783f4567fa411601b00df3d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/player.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/player.txt,748,97baae4c3e78c28ba1180bc1bb8e632ce7044cb093812f24f8539ca267709766
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/poll.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/poll.txt,966,9a3ee6bc0b28c8f44ff8b5c3a1011ddc568ccdbf8013dff76ff8d295dbb7f520
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/portfolio.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/portfolio.txt,3126,33f50cc688ca39be98e79b6ac402d5297763f53951336a32b7cc8eeb328e34e3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/pricing-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/pricing-page.txt,8161,bdd925651426c0e8f67c00796835ae6bb3ff8841f4af194637153870747bd839
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/pricing-two.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/pricing-two.txt,951,3adbb312fec0cd32af4401dfeca66cea025852a5fbf0d3907bc0cf824fd70efe
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/pricing.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/pricing.txt,2974,f391b6d3690e95a4783e095f4c40262e632403a86b9a77ecf6b10d1f9037d601
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/product-detail.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/product-detail.txt,1064,5c17cbed803978cf3f5d0f8c39bbb5e07e5d9382617a3d897e0a2a78925628d6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/product-grid.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/product-grid.txt,926,6b7520b4d236a234ddd7159b8f3b4c2ad3690f10c1081c5956c597fb7b00c0c1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/product-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/product-page.txt,4985,4ab5d3088b1b6e8b1430c5cb7d64fea0dc02deecbf9501d2041881b547c33fea
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/product-site.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/product-site.txt,7141,5ae3396ae236de317377dbbb93ec6a6a34fd58bd8895c72f2ec358ea9f666e22
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/profile.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/profile.txt,835,7459bdf108e46c2fc2f2b1a05c4d88a3e46c88ba662e2926f97df176780dbed4
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/progress.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/progress.txt,1102,ce1ca5a200ddcdc3342d869f8dbd697719be95a1bc96815d3bfc6f899722ba8b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/quote-big.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/quote-big.txt,509,dc5bacc5283bc91bfc9ab80aff51a7c996c60b32d95b5c42f7ca64945ce99984
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/quote.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/quote.txt,552,7109a07e239e4618748b6eceb5ae7c760aff22bc7a029fc53c1541fcb002b076
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/recipe.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/recipe.txt,1210,d4696097407a807af106487cacacb23bd0236475577622afa71087bbbace6044
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/release-page.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/release-page.txt,4101,73fc93e8b87a9a0d510e26594e41cdec9dc839a4f4f8fb76d74263a23c9ed502
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/reset-password.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/reset-password.txt,352,ab764eb0af2e396b6aa437754f83de153705862b187d2e09e4c2853f6710652c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/review-form.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/review-form.txt,796,2576a7cf0c94184a4fe678c8df7960f64fedec06f5d11c9337710f87ed1440b7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/roadmap.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/roadmap.txt,1341,23721b8c4d8badef28ea1b2f866174b1d0319c8b6ffad3e10f3430d6a041550d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/saas-site.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/saas-site.txt,9875,cca96edeafefad628d4d97184fe4210c219b149a7ee6dab504a0984280da8689
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/schedule.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/schedule.txt,1128,355bd7d18cb634949b784bac396057c64fcd983a6d88cbd0798b3e2055c1f71e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/search-bar.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/search-bar.txt,449,7cf5f89d7f2ab40d5404a13f2409d7e3c7239122c09caee8475c698df9d5e915
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/segments.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/segments.txt,450,9434b2c5feae777ee14d4aa765ec090ab2cbd4960301d32db401dab508690d0f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/settings.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/settings.txt,2173,e75a81e17e64bba212448fb2509a1a604f182b3ad0d16673dfb5ed1b1aae6467
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/sheet.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/sheet.txt,761,380e28552000778d2951a01d45f4365ee243c0ab79c79a8baef504327644dea8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/shop-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/shop-app.txt,235,639d3d8f1fb6c9598638204908bc6b027f0025d0d1df757a1064311491f2a4e0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/shop-grid.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/shop-grid.txt,877,af13240c1f29bb7948c7d97f077ad4d1aecdf2e1308fd4f9c0be45f87389590c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/sign-in.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/sign-in.txt,1109,c5ba934b355aee13c8bd91125815f890584ba9bb3eba0d20bc6c8ed9ba35bb81
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/social-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/social-app.txt,211,7f08cdc6787259ad1d9b6c11f36bfde5851cc0b614a8b8d8e979e2b3205e152f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/social.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/social.txt,2589,c864b90cfeb789c9cac5f710937f2821129b34380d88d8af883bd2b94b4e9272
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/stat-tiles.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/stat-tiles.txt,1075,231a7b76d54c7ccbea45fe2bd0c469e262eff4b21546893796d757d1f324236e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/stats-band.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/stats-band.txt,679,be4bc2ed5c2cd4a4ece2900b4203d213732b3d7ed36d5845faddc617e24ca0c1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/steps-numbers.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/steps-numbers.txt,907,d8b3b455d325c01826c14495b8aec57cb2b6507a15b7ba3802a3eced77b47ace
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/steps.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/steps.txt,1145,fa7e2a92e124a86ec734444e8709254868f797680e3a669f7d48e3a723b12c17
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/store-front.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/store-front.txt,4105,af30531ac0ed1af2d871db93c3870f4806dcefcb0111c95ffb062adb68aba4c4
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/stories.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/stories.txt,1170,b3dc404f048cf28a110e72a1e287bb980cdff447d31c0648557a2c62fa9b6b1d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/success.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/success.txt,456,b9a0e288dcef9936fd4e2056321be07c6fea988d8fafa371d1fe69be6d013005
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/tab-bar.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/tab-bar.txt,729,eb96f978e9591b98b1c850df88ed8aecb97af72145d2d25e0805f853def1a25f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/team.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/team.txt,824,4fc0a85d4154f907794d14c1baba4b33d99908993e2750e45655e800777908b0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/testimonials.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/testimonials.txt,945,ccdc817dce295016c8b58cf76db5fc20a8058b34ff727adf22fe4ec70395d205
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/theme.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/theme.txt,522,e73030b4668336221ae67a13f3932a6d50ea5e8ecc8523c675d90d71dc8ac1cd
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/toast.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/toast.txt,263,cd9df86f54f3be2475ab80e09dd8b419aa94b0793d5f5dee0e425fc47af01e99
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/todo.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/todo.txt,1022,a3dd0d8edb6535e9bbed1d655a8315b5c4cba19d8c0025b7ac3fa29bd6bcc5cc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/transactions.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/transactions.txt,1562,dc56e40cfccd9048815d944b026ad15b3a3d2d6db7633ec0b186c35f15ac3035
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/upload.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/upload.txt,839,d4c45890d79bedf2d3d8f7cba215cce7b8c7fb640622489e8aed09fd73ec2489
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/verify-code.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/verify-code.txt,759,ddfe906a1f0b4e66c7af3026148ee3f7e85bb4bcabe21103d882c1f727a01031
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/waitlist.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/waitlist.txt,605,de5331437e7b02abfd332642e29d7a8fea8851cd0b938fe7c2fba60a4c1f2193
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/wallet.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/wallet.txt,1016,1c4a35bd61f3efdab32efd0787b535dc35718fc23bb1d8fa24f9dfda03672487
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/weather.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/weather.txt,1078,344bb638bf63c67bd5dca5045a48e6b6a716752a19c96f1f411090aa05bfa460
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/welcome-flow.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/welcome-flow.txt,200,5ca849b43ce108d21d48d173bf88656c04041b7495fb2030c698f17a9ab72026
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/welcome-ideas.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/welcome-ideas.txt,593,0250a217c05e01f38ad37b9cbe9ad8972235d5a25a3d51812d7ad1e59119e73f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/welcome-safe.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/welcome-safe.txt,583,f6abbbc1f8c5ee26d0bd88137040ac2593f7cdc7047c62ce4b31d4caad9a05a6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/welcome-share.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/welcome-share.txt,578,e0c61691760714654da57a0a9ba31069b442163ee40a9ca484b5f553cfa74278
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/blocks/work-app.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/blocks/work-app.txt,186,6d071e950c6bef5a1632b2563d9a43e7b8a8678a69ac2def596ae7fb3ba30bd2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/bridge.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/bridge.rs,27169,9393fae336f16f4a5b7fb8545ed653907bf237cc657ebc3e74ffcf8859b731f2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/crop.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/crop.rs,14984,b2628276f1e8f65fda70dff99655daa56c71b4c4920e726c4ea4dc177a14a36c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/drag.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/drag.rs,26554,e2b3d60c8aab38014ab92e910dbbaf1b740ca2cf69fea5fc02dee88d0be8aaee
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/draw.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/draw.rs,23063,e2ac754fc546bf5b9a64a0584d8118f5ae19c86ab7b2254ada85385191096ad3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/handles.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/handles.rs,19243,893c283aa28815a9552fb71744fedf93ecdcd17923b1cd8a8b692f6c676f1b34
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/hit.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/hit.rs,34435,bfa1f86d47255429b408008c42760e7b45a1bd8cb3849463e874f535d5803020
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/links.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/links.rs,15859,3d1945236b496db0de32e14d1bfc04aa5c6a9fd9fcf4426bd3d72263f0e2ef78
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/mod.rs,13581,8461ff1709e1e6b684a5cc10149e301d33259fedeba42c0410cbca53e87d1021
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/scale.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/scale.rs,5887,e0d18e1231bcee7b1aa3bdc21e601f0cb4e900aaded36c9c24ad5ed87c17af50
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/shape_handles.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/shape_handles.rs,16714,95a187d80a40d306a934fb0f16c238788e372fd82f10280056794ed389dfcab9
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/snap.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/snap.rs,12291,8f012c63b759975e5cb2ca48868bd1ee23693a5a5bb81814444b7b7d94e76a59
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/vector_edit.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/vector_edit.rs,73773,9b20398af6e1129a057deb4358c91572be8c09e09a42ff9a561315ee4fd30279
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/canvas/view.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/canvas/view.rs,5075,e6e60ec1b5d36ab86df7ee2a1b92e8cbbdcab1fc134ca5aecf6b7606f5ecefc7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/cli.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/cli.rs,35713,5567fafd3361bb247850386c1d5511c96bfb7aad77e57c1f6681c6f910299c0a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/cli/tokens.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/cli/tokens.rs,8401,7488b773bed2b8308b83cc3973a5fe659c5b409049a325122da5a464992ad442
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/editor.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/editor.rs,29551,c6fe87f8615c06b1d39e99d47a9e0c696b18267e8be87b1805ea3451f5293892
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/figma.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/figma.rs,30435,fcd313cf2d037502857538c47ee525ef767802b79bd7d077cbd3fcb2ac6c9efe
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/file.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/file.rs,80113,8ba3cab90e47524ea0dffdee63bf3d4c0cb02e792b165209ddda5eb76e41a21b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/folder.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/folder.rs,11613,3104813dd81005ae01dfb0554cd9e4541f12ff9cdc9b27362b70dcb687f11ef4
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/build.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/build.rs,94838,841986fb66ab637b51858d7e7d42e0a5ae1b8f5f5c63aea0b40b732b0c512a30
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/css.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/css.rs,32731,bc38ce1e1498b3ce53faf1ec1d6950c869317c2e97c5e70cf37000e8bfdefdfc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/dom.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/dom.rs,16011,345f42a1af158004efb11f8ccb16896acc5029e60272635f757480d56c3511b1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/mod.rs,18914,92b104fc4be43adc84e512961688355a58377fc9846457eaaf800587a80cb649
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/style.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/style.rs,20817,20985fada6b73caa004f1c073d6b9b1993c56736df66b8f7dd8548c57b6818b2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/tailwind.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/tailwind.rs,23928,ea74e1c0817406e23600dfb6d9911efef28e0eb785a6dd96f61c074fada174f8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/html_import/values.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/html_import/values.rs,26244,556e4a1fb113326448a22bb5f79e49b67ac1e99c582fd75bae6d6feed375c67c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/lib.rs,865,fc2e22da825d3c5e814a62b8e3c6ba6ad0a65494ed7cbb99bfcd294fa59f4787
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/library.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/library.rs,4690,adc909e7e07d6ef4854b7b01cf368783c40fb88a76cf10fb53124c932ef7b64d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/live/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/live/mod.rs,4027,ac3aa49f4eeec9d9037e24b64c0a9166fc4b612ced67b240f98911c3e37909f8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/live/session.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/live/session.rs,17837,2dce69c8f7caeabf5ad92d3209d52dfa05486a4ed52358a118ba2167311c2d53
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/live/tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/live/tests.rs,4748,ee5863cfb15bbd1b26f0c0eb0f3c3686c66ac0a00454d22a7d88baa58e776bf6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/live/wire.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/live/wire.rs,5026,c2f4475f5810868a37135c351d78be8f986b71d45913ec0e04adba9d0b435b76
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/attrs.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/attrs.rs,50943,29a127a7888cf97c4e15a11ff8ad84b92c71452e1b2a65a278ec6aed99af904e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/icons.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/icons.rs,4961,9ffa417871980f32713021b86005381a2862181e5ed888abdb048aede4d54e5a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/icons.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/icons.txt,5286,c98574038cd6d900cb348b0aa5d3fd116d18e10e08d6ec096a2f11966cb21145
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/mod.rs,2901,0d5e25eed58447956e7262631c1208d9617cefc5344ba3e6b35d31bc2864ad7a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/parse.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/parse.rs,16181,ecf237b2164a6e9f281333bea1480220ad46f804658ebbea95846857e687f284
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/print.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/print.rs,7445,8532a23f90feebc438d7a98eb3b92092419022883488442b4d89ba7ae3a448f1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/sugar.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/sugar.rs,30569,68f9de380e82ae92c287cbbbb70bcc98efeaf99f1180a71fa507fd556f5172cf
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/markup/values.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/markup/values.rs,21841,521ea86d3531404e8442a440bf49bb334e9dd55d6551b3aa71272f314da20290
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/mcp.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/mcp.rs,9957,300ecd5399f0d9d6790108bc494d2f51b1299bd309643d4e2f5042feb1534be3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/cli.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/cli.rs,5282,eef2d2af79f18446f14bc835399d9f576cb06305ec44f096f7d67e85ff68fb10
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/diff.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/diff.rs,17098,008f9fe1b0c9558545b4af9ffdfe40a38ceec0a8d291fbc6e98789b9fbcf610f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/ids.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/ids.rs,10918,cb956ab3df545d0adc54f7a30fd83282938590874a79d1ae868549d6ce647e08
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/mod.rs,21772,591310de025016d5a39d2bb35f4b3a4ed4af4e3875c9daebe5f069f460bceb75
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/order.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/order.rs,2888,a93ef33ee01eeb40a6512fbcb296f3152b5a8dde29ccabb348ac07242f7fe0ea
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/tests.rs,20128,231cd9b716c6156914eb000e99bc4ef60d7db99b57b9e2a1e7ccd28c30a60f04
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/values.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/values.rs,11919,7cd3feb97bda88ec3047570ad3e09d7067a2cd93f0803937315a1b27dc0afee9
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/merge/words.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/merge/words.rs,6634,375d9c026beb769581f16c4f249e0c5b94266ea15bb9fd529aac2d90b2c27bf8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/arrange.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/arrange.rs,45565,04f4104374183522b451377407253be9822b1b322006ac2759083929109e5a8e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/arrows.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/arrows.rs,11397,1a85edde1e095b2b8519bfdbeaeab9ee491fe9a0ac5c42f65ba130e62fc6c0bc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/assets.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/assets.rs,24557,83644e507ed252c02c64a787aebef09842a15989aa80e4d0095966d533684e92
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/clipboard.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/clipboard.rs,37577,88f8564a1714715a1ece61665c9b13d3288245889973a19b279b1c6fb2ec9d26
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/colors.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/colors.rs,19306,9631286ff7f823c376c20de90e0d1d116b639c21961516fa8945c0535bc88347
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/comments.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/comments.rs,12309,b35fe19f182c0efa62ea999d0301ad26dcae0615c7bfbc3f1da5376e5b8c3145
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/components.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/components.rs,33894,a563e05807be10a5abeabb7eed672ff7b55842e8bd0ceac98ae40009791db856
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/cutout.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/cutout.rs,8931,a16fbca141e5c36c01cf2c2d19fbff9b00273877e5dc47e23f1a5392c9df1d9e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/data.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/data.rs,30483,b95d41d210d9a606d69f6e4a9720efcf2730d6c92d34a893e2541d6c682074fc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/design_system.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/design_system.rs,19671,1e2145a02989001399810fe60c4c6b1cddc1d5dde16e782417b1ae628ab95007
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/effects.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/effects.rs,13712,e9652627db0010baee400dc5b52426c530d205d361409f4efe9640f9644eb9cf
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/entries.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/entries.rs,10293,0496560b755ca659dc5de027bc25bf6bc157bab4ac13e9a355f637ac178d5c99
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/exports.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/exports.rs,9736,5ae8917dbcc4b609b0eac02c05e23f7ab524ba49071858cdae7e22b43d683cd3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/film.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/film.rs,11497,30ec3b7fc856cc47e2aacc4d28fbf87e3a769b7cca5fe35aa9e5f0c63c28ea22
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/find.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/find.rs,18159,ea75d6d1bb0d5c24e933f8106ef93099e4b3cfb256f9da53693d1d3ee74c6437
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/guides.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/guides.rs,21570,69e27bb1c444f8aeea0d25bab14ce0db9a81d003cb22f36d60fdb094f7238790
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/handoff.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/handoff.rs,33564,38f20633b037bb61a57757c9ea632618e1c108a856b10f2b9406a90565cee122
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/instances.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/instances.rs,17044,9950d0345615b120ba936626f3a743093d74d4bbaae99498eb1efc482a047979
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/layers.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/layers.rs,30049,7410b38a9b582b3ff5ca9fd882c2964926de1c22a1d7e46181ef9be47b17836c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/libraries.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/libraries.rs,20454,b213a7427839be2b193b2849268d66e76d53787826f42c7ce2cf578cb554eb2f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/look.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/look.rs,10035,9d59bfe639994ce84cbc17a7ce0ab9a5f8c6832fe43fa6064008c89620beee28
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/looks.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/looks.rs,8223,154b44d26a7a49fedcc3e5d0f5fbf9d11e1de33232ead67e2edcb99fce5a45e8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/markup.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/markup.rs,55383,df022fa588e774b90e6131bf24195e174d61650fd3ec65634f045187bf69d990
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/mask.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/mask.rs,4964,7662f21c6f0ef8536a12a10857caa2b1773a7f30eed6c673246883b064b9dc90
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/media.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/media.rs,19776,868537dc31adb57c88943b16c2f27c4488aba845fa014cd3ec76a92a23283b7b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/mod.rs,34654,a7d90b39f61c92e92822f3867ff077e6d9ade497247765304176862140520afa
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/motion.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/motion.rs,20622,012e537c8a9cf5164f3a72bda4d422cdb3640664fba47cf722e9af8b48fefeba
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/motion_css.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/motion_css.rs,21642,5896fcc2f3c5a662b6a2669ca0c91bbaca1c70c4d329f3346475b2dd7f3554c0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/motion_tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/motion_tests.rs,14404,58d3c5b0c9234112d6d5bcd5369a67e49733dc79f4ba908064a8917e3d074d8e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/on_canvas.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/on_canvas.rs,7497,90f57be253aec58305dc31c63f28b804c16447a6ebd66ed67e69a005f13cd3d7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/original.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/original.rs,16123,2da427a5313f4b56c58d978d914b251e94a1bed2d4436f369b47284ae4221196
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/picture.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/picture.rs,10011,10014d825c930628379934c905b3900c8b134cd53e630204f225cf02567990ce
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/plugins.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/plugins.rs,9132,0373a48b149cc79136186727d5c6ffeeb639ff96efb1a0d5afc410a8b8b3bc3f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/pose.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/pose.rs,13192,612ac3033c60a11b20cc6d65dbde3fc8e13206b9639c13a04fa7efb8f9a1fc9f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/properties.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/properties.rs,28467,bb417b6d3846ff28d6bc025b928ac009e4d78f4ba97d5e860d3d690e74203cc1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/props.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/props.rs,12062,c1dabb85c50578d734647b7a54fddbe078e54309bb8f364e5b52562984f79b56
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/prototype.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/prototype.rs,60105,2966aa4c162f62332038b29c89680832146720681d899ce04b0aebb6d9915420
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/repeat.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/repeat.rs,12583,2226b96a3c7f40d4e1287b379550703c2449a5d2d34498d4e4f868074cad9438
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/scale.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/scale.rs,16068,4cb2e592a1cf86d3d29d7b025ac738f64edc9ec553a4f5bbabb96d29de9ff1bc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/sections.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/sections.rs,3428,7f33436a4e100cdd29b1ccac723b887b501a2d01d05fa20fa40fc51f05946b4d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/shapes.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/shapes.rs,22101,acbd6ca7ad3bd06d83ab709484afa9d6cc7c8293f6352fe86393f54e680296a2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/styles.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/styles.rs,18286,a2a9c154e1ae6640c8abe10e9b2e59851030f2c9ff19a4ea5ca8f7e4252fa354
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/text.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/text.rs,10324,625c76659ce6bede9d8387f8765fa1bd0a934d159e29256b356c8562ffde5d49
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/tidy.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/tidy.rs,21649,1b9d8122a6067170a104e349aac4c4e7f59cf9a2e10c873e493f7617b9cd7180
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/tokens.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/tokens.rs,27801,8d27d59f294839a3b0230b4160b349b7b48b6da8ddcb010035e1808c2d6141cf
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/variables.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/variables.rs,52252,c254ed475e648f7997030c7108fa321c1a53442be64d797088c7561659cecdbc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/variants.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/variants.rs,29333,a85fe5008b487e6e45448b095d2dd3ec59d89543a7e4d524c815f1effb40a020
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/ops/vector.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/ops/vector.rs,16888,37e2062a1dfef58e2facf7a25f1e173920eaf16fb15db84a3beaaa5f16daef39
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/paths.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/paths.rs,5192,79b4a83ba5d8ac0b8602ef08aa7f95a8756e3ead2b8c3031052eaad0e5bd46db
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play.rs,55865,74b1e616bb9a560f5c715d204c6e2ee3004d776cfd12330bd6789985d1e19809
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/html.css,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/html.css,989,a6d1e7eef9a66f8c27b01df37140fe47d9dd9c716161c52da36df4f3be973f5e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/html.js,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/html.js,31045,3522cd9d6829054d33fd8fd91e967f67e480a68589952160254a7fb19dbdd958
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/html.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/html.rs,32652,dd63321cbe665b2b75ae5ad421c9cbefd3c1e049920f6dd42d8779a27de7d8bc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/input.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/input.rs,13438,47938064c34d7215c3cf959ef0f51d0b4357c1593ae3c94765e0bc3851619e2e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/preview.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/preview.rs,3895,5b63e70af473ae5a4979f572d86da76d1cfc131ac971d3b6d5dddfccbae0238a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/serve.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/serve.rs,5546,9156c541bb40d6439a6e4dc0457cc882be0b34897cf856d0aab7016c6eec1c0e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/smart.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/smart.rs,30530,7f066429377b8d26a88662159d3a38370b9e051bdca58dc3d5cebd61eb64b08b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/stage.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/stage.rs,14906,1e7f620dac9b32a9239e7a9b10037e218d9e5bec697037c1ddfbab094be3f651
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/play/tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/play/tests.rs,47043,347cda85f46edc11aa9163d07631f967ce4736f5e0c70eda4f81831823d33730
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/plugins/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/plugins/mod.rs,172,05e50a872b4876e67ae29f72c86cd832fdd2f1f1565218ee263cb05114feca04
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/plugins/script.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/plugins/script.rs,32744,9e58b9a1321ad6c13f3b553eb42e5a75fa7e31817fad09b44a16a8bce880be90
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/plugins/store.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/plugins/store.rs,8181,b937e413c8b67a2cde05bf1463cf8840f6941fc71799dca9f8ce5955ede6bffa
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/prefs.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/prefs.rs,9979,1e7d35ad51fc8b66800dc44e6c40060e6b16e7cce4da41839c2e1229eefad35a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/proposals.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/proposals.rs,7868,a7f9aa769e6f2084397d49c9791c1509eca83ca2bea6623462d6535529274da3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/recovery.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/recovery.rs,14164,9ece1c002e5c549ee455bb3902731924bb4a7372b11c346ff91a0c1de12e6dbc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/draft.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/draft.rs,29775,dc97a2c040dfaeca9a6025ac2a8a8eb09eea04a042d680a6efa7b249359c4b87
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/layout.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/layout.rs,4740,299e473388ae5a5b23e128f933f17184bfcadb6c28855cb5d79b673372e4c70b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/measure.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/measure.rs,46939,ee4487e7083011cea3b206eda866a1a8f5708ca1a3b453b816e4cde7ee936f28
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/mod.rs,490,f039d571f809a9db7ed75b2c68e62200c42a9ce27f218b3608e33c3d3bb6738d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/pixels.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/pixels.rs,5651,37183b872a982354e7ff4c8997812ca2baeb2c8f709828853852e19eaa9f49c0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/shadow.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/shadow.rs,9034,70bdc656a9b08f02d7299fbb25e5a88969f7e87fdd7f2247baa4246d81965e39
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/source.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/source.rs,3794,2b371b9a80727ed6f2e2105ebe9c224015582ff10ed17142de8e8902ca8df644
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/trace.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/trace.rs,6000,4c9a1eb9d8f7b2748576ec4e4fe1909e808232ada0e1875ae956d4bda0b63ec4
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate/words.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate/words.rs,14070,511ff86ac9a3202e1844a83befbce1f1b20f2b6ccccb6784a1c294ea21ce48ab
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate_match/fit.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate_match/fit.rs,31530,22eac4740f9ca62833ffdd7451c9570cf8c2235ec865f33f8c84a8abe350bc10
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate_match/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate_match/mod.rs,8303,7adcf3261bd6203aaed8a5c283c0e1789b3ef83031323e4d4556dc3694d5c62a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate_match/nudge.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate_match/nudge.rs,8066,c359256949a1f4fe76f4cec6b2b19a43256ae6ef854568ff049472512d4fcddd
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate_match/score.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate_match/score.rs,15837,62717833ff14fe7aae25ced050266be775547ec33f02fca07618079fc2810887
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/replicate_match/sheet.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/replicate_match/sheet.rs,3367,94de08cc3971a6b31580fe310fab4ec4d0dd8513089741fe4493346f13639cd2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/review.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/review.rs,46784,c194bc40854ee6682e0802cb46d7cf9425c311864dc18e9f8c963632a76fc03f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/review/tokens.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/review/tokens.rs,4530,b14213c3755b9f1ff2eb994535bdf21abbdb71fcb9dee9d97aa10ef1bf156704
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/showing.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/showing.rs,4187,7831c4680ee09dde7ec00bbaae5c8fc7ae583f9163c43920c79ead6f07cbcf9d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/base.css,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/base.css,3491,c8646eb7c3890ddc522693f79c89577fc98f8d1e1107da4c26a97ce1df05b573
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/blocks.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/blocks.rs,24752,3fd5cb5c75ef5197bd9ab8ddf0d3b75237bff42c03a0b6fe2f74716dbab6d660
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/build.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/build.rs,85974,e83fe59b9271fa45db8b5d6ce461e908c6c5d3e6af7054728bf36464ddbf0c93
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/collections.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/collections.rs,31749,43b58efd711593874d1e0c3b726533eca11149dea2682ebfca1f170d80482dd8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/edit.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/edit.rs,16350,27571fb353beabbb53844c6299558e6292b8802ec8ff1cb24198b98a5013c28c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/extras.css,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/extras.css,927,a0de145e878a30f4d10d5296950ab70336ffcb717151bf59f7a28091b4a62dbb
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/feed.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/feed.rs,2210,28556270ecfad315c99cf907f530f484fe467e381ceec2983748870b626f155c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/files.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/files.rs,28599,f79b2934520da4ea53d6ee04a91570c20fb817797c8f846bbc518dde123a4cd9
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/flow.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/flow.rs,15531,eb2fcd15a4d41200c190df2dc19ca73e2e5cde1c9418faedc22e436abc4e38f8
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/fonts.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/fonts.rs,7739,103df6c02771578683adf4b3ea4abb8f9a8806f224bbe7637f30e2e1b61e9cd6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/forms.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/forms.rs,12595,770e2118f8d2b32b16172be646f477f2c988bb53e7f7da50fc67ce90590c2c38
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/html.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/html.rs,6918,98cbeb8065485f31f57a265062c3dcb322a531036fa34a866c8522500c8da7c1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/mod.rs,1298,4a646e3c22ade4eb80fc0b52d7c8881b16f4e9b1e0a515e74d01156e56b5a57e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/modes.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/modes.rs,13654,3fcf9c1818827c398fdbd7410ceab4e54b3f8b680b156325d17cfd76e4e0d44d
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/plan.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/plan.rs,11653,8addb5ddbae53b4460efba5936631c9ac3f1d6c905020ec69a5de06a7554ac6c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/prose.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/prose.rs,15770,f0170f877195bdd9a7932c02170431f5fcb68116b902a9b02afd23170fde0bc3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/report.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/report.rs,2757,d0efd61d508f6a3e3c5cc5a6d72cddb0aa48410e27de8aadae5c800576841f09
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/site.js,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/site.js,3101,53d6c0bdcaffab6938dfd560682379f20279304c04b8adca7085930c71f44a9c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/style.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/style.rs,12656,215ceb6aa2227afe999c28603df606562d6d55ab956d23a94d961fbd9952a4e3
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/site/subset.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/site/subset.rs,7090,c6f01f106aab0267e3b68f171589078ce20572d05538d53efe8d4adc0be12518
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/text_edit.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/text_edit.rs,49247,6e5186d4cd84306f64d0e865f8bbfb1f48a353e4730c153134d06c64b257db34
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tokens/css.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tokens/css.rs,23172,e7862273a80e0bc0a8f2bb525f8bd8c7e144f7978953292d959042735901e29f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tokens/describe.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tokens/describe.rs,9661,03d5cfe584210d4d0259bda98c323f80869c4f1d05cac645b5acd5e11ff0da92
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tokens/json.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tokens/json.rs,32652,4fa67e40550cfa76efa6d12f63afc49b9e092bc4ec72de4ba9c3d66578291c5c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tokens/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tokens/mod.rs,8437,7a50b469b41681b40268ca6e6e5d8a97974067ce2836994678543088fe50ab79
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tokens/tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tokens/tests.rs,18957,118abde2ee96d05e78ea187564eccfb5507e4bf2792a8aaabf22a694414c187c
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/arrows.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/arrows.rs,3338,57355549a2d8a03b3acc999af1d88d115460c534c3fee0043c56841b1fee9fa7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/colors.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/colors.rs,4880,5dd8a9f328fe89047c55bcd56970b66d616040f0deaa45a6a5a4bbeb62301552
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/compare.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/compare.rs,16574,c91573ba7aac683ee5627fdb547fabe5f9bb614227a12610bbb3a96d14eccec7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/components.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/components.rs,12866,122b12629a4d0b78dabb416ce0b8b1c6925bb92ae493d9e2ee4f04cba0043b1a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/copied.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/copied.rs,3918,6dbdb6fcfd84ec6c288228d2f4704065d73efa8df722677b3bda87f5618a55ec
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/diff.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/diff.rs,2848,61a4a3d4b0bae9c739f29b675a0caa5b0604bf58c2b7b37544c9ae056a19d9f0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/effects.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/effects.rs,5340,0636ecf479fbd0b19d98e0e5f1745e68dba40be8153a805c8d2e17e7c1b88d4f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/export.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/export.rs,14517,d92420fdd0223fb00e05778b21e417a2988eacc1662e48be1adf83bef525c08b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/extra.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/extra.rs,20150,ebb0519d6b87182a1141f278a49d92b0c1b92c36f824ebfdb265c0dd117e9a34
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/guide.txt,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/guide.txt,5630,937086ee4c421cef0768e1e4f01f78271fc8d3754a89d59da3cdde6b90cc0af2
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/journal.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/journal.rs,5932,ec0eb4f9287f5213b7f1096d08713fc5813ba1f783f1265b73fef1fa3db34808
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/look.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/look.rs,12726,5812d8ca1a5c7bca8f66099d9cd4e92a115a8fc2961dd0c234cec4a8a2fb9cc1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/mod.rs,43120,6c3be43c00dc219f49bc7e5d81465f075489272bc9a55c5cc94bc83e022020f5
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/motion.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/motion.rs,16975,58859a5a168be84bbf4a57cb3ed8ec3b042f7e4dabf18ccf6ffdc820c8d6482f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/operation.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/operation.rs,42979,2e8f3d50a979fe44caf513d95faa0dcb77c1b8c9e4a13254dce46328ed86fb2f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/path.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/path.rs,6529,d32f9e8b4f1a0ac0db6fd10b441c9dc440b2a0f0d7a98cac600cb7f4b5159582
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/propose.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/propose.rs,8921,796723875fae3f74f047816b5e64a71fabab761e336d09606db63e0ecd4f99b6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/prototype.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/prototype.rs,22772,4a4b309dafbdd958e659ad45d9ebbf21975fbd3cf34f52c29020b35204fd4e39
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/read.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/read.rs,11978,1691b5809399e181f2a94151fe7e6ae636ee68caffbe6f9d7fd7c83f8849f573
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/repeat.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/repeat.rs,6646,8d0ba0d792659726141ae6427df8c65e1a9b7a7ef566bb3763251a6d2747b5f6
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/replicate.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/replicate.rs,12710,1f98d73a415f2b9917ab3eb821b162558ac0b057731243d84b968e29952645c1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/schema.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/schema.rs,7283,476564a6513978d8773905c6d8ca05b2a6a5163163fc426573b5b32a8d2a6309
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/scope.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/scope.rs,8423,165757a863c9f3495fc3baf264bf2068eea481424932a82fa9b1bc36adc02ae7
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/shapes.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/shapes.rs,2866,392944fbac25bb5dd580e64c8c2a3bc1422f3c6ea57885252d71545135ebdd77
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/site.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/site.rs,18307,0b45b4dbc7b17b916635c69a6de487fd14843c84856213768a60981ddb3319eb
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/site_data.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/site_data.rs,8807,86fdfb2bf41d77ea69b569c4fbdfe51a5c096d4ef593b009190dae59f2ee540b
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/system.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/system.rs,3062,5d32c5b98fb331850b5e8e258d9fc3bd0a97764fa847c3436373aaf2e74073cc
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/tokens.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/tokens.rs,5799,0a4906d8db777f9a1bc3b069a86e0f531a44bca50b51b1d7b1ae44e4040032d9
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/variables.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/variables.rs,16319,6bf1ca847e447fc2221b3ab416f7d9a65b5fab4e06b2eaabff4da011a792069e
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/tools/write.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/tools/write.rs,13672,9291de126a23cab88dfe420bf56e13bae104b91fb6f8eaf44fa41ccef32d1b3f
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/versions.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/versions.rs,10700,96e7acc80ddeac5f9afd2fd00827acd5a56c814273a013cc4b05adfee2927728
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/video.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/video.rs,16412,f448720af1f54bc40c531176069074f28a04b2739cbfe1d1bbf057f7e38fc2d0
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/core/src/video/tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/core/src/video/tests.rs,9697,16b11d223f10030bc066d62e5aac2a3f54b124732f2ad115cf9329e141ebca91
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/kernel/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/crates/kernel/Cargo.toml,216,74dd4406a4c702c1c050cddd8e5363d5693780a02b0631b13fee3e145c01528a
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/kernel/build.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/kernel/build.rs,2396,52454c06c8dde6b73dc45cb368aaf368809e7d3ed3fa19198a85c1ab4a646de1
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/kernel/src/glass.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/kernel/src/glass.rs,10766,c04eba29550924110c333cadb4d175573403bf844b21989c4423a845aa8c6812
vouy-design-0.4.0-source-only.zip,vo.uy-design/crates/kernel/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/crates/kernel/src/lib.rs,8557,ad260378bc2162e0186fb3ebe2ce297f4e2df0ffe9e268d12c4b9a8c3f285b5e
vouy-design-0.4.0-source-only.zip,vo.uy-design/docs/INTEGRATION.md,vouy-design-0.4.0-source-only/vo.uy-design/docs/INTEGRATION.md,5764,919936067499be23d3de86a7eb8c8ad543c4207dfacc8c8543543d4a10439710
vouy-design-0.4.0-source-only.zip,vo.uy-design/docs/LIVE.md,vouy-design-0.4.0-source-only/vo.uy-design/docs/LIVE.md,1554,71242d3a4902a1b6fab1777ac3b6f8ebcd39c21e3fd1def5ecb29864404f8c82
vouy-design-0.4.0-source-only.zip,vo.uy-design/docs/PLUGINS.md,vouy-design-0.4.0-source-only/vo.uy-design/docs/PLUGINS.md,1955,2a1b8b38afbfc18825672e5d3fb49b016dd97980f6d11b34a52a6677341af8b7
vouy-design-0.4.0-source-only.zip,vo.uy-design/docs/TOOLS.md,vouy-design-0.4.0-source-only/vo.uy-design/docs/TOOLS.md,46286,c68f3cc499c5439dd539998eabb943a4ab3391400b72011acdc2548a12eb6ef7
vouy-design-0.4.0-source-only.zip,vo.uy-design/docs/screenshot.png,vouy-design-0.4.0-source-only/vo.uy-design/docs/screenshot.png,70273,072527b367d94ca4a59ba4ff4e9d8525bea4d337af4ba84244ae5c1670bf4041
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/build.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/build.sh,12992,5096cf12c277675d92ce6fdf04cf32d00695393ae3a21f9154f6428e7915f553
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/gate.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/gate.sh,877,4461f961f1a7714eb4ca5296784d977f8ce4415bd447159ba6aed0ab07ca80cd
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/appimage-runtime.txt,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/appimage-runtime.txt,41612,c26f53ad1069db38d2899f64fd00a459e3eb1defa9fbae5b254fdf63024f2702
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/check.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/check.sh,6353,1d12cb0d979b4ef0d7317f95e4883c839a9e2bef02ac345a37073b5291ad22ed
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/copyright,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/copyright,767,a9b62c9418f677f9a580ec8092210be1a929729847f76181df9ae648053478a2
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/install.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/install.sh,3691,6c1444d7442a2f1443531327e55ed7dc2355f5ed4f0169782f9bf2d9bf7e6011
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/run-header.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/run-header.sh,1933,96f9e8f74f138205d61081598e42fa1cda5e7253775b75730bbca55f9be8db12
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/uy.vo.design.desktop,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/uy.vo.design.desktop,323,b44c40d2ceba966689f82237fbcd381c0fd23a9c60e939b3089617bed57746aa
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/uy.vo.design.metainfo.xml,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/uy.vo.design.metainfo.xml,1193,b72de2f6190fa4f28b0ce849bc3de8b31f6f05c3bb628762541e7eadb481c7d1
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/uy.vo.design.xml,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/uy.vo.design.xml,342,4c9cf72af327f9d79f221e119d59ce05e8e616d1cc9441ab629c025440312776
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/linux/vouy-design.1,vouy-design-0.4.0-source-only/vo.uy-design/packaging/linux/vouy-design.1,913,c37c129706f9542a69d1e9d5e8f9bc6a943b8984b6134389804c6a3fecbb0ecc
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/macos/Info.plist,vouy-design-0.4.0-source-only/vo.uy-design/packaging/macos/Info.plist,1645,0f9449b4c42ecd1bdc9ac61e61ad856e47ba1afda890313d71e3a0365d4c7e37
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/make_icon.py,vouy-design-0.4.0-source-only/vo.uy-design/packaging/make_icon.py,4033,549774bfd7e5d2c29cea21a7320dfdc5366a98f12cb3514420d4814b5d31307a
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/measure.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/measure.sh,2143,bbd610b9988fcf9bed5dde7df4c57d30ceeb70687a864a2ca9642868ee263268
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/third_party.py,vouy-design-0.4.0-source-only/vo.uy-design/packaging/third_party.py,5370,be62a96be229c0cf9f79b9433b858c4fc432fe92f215c1d1642d5feb06028e80
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/build-from-linux.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/build-from-linux.sh,7671,11fadd628db06e3ddb89d3fbdfc21e95d18404ea2b32676c438418e83b78a381
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/build.ps1,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/build.ps1,1025,60b32a803d0dae0a54bf314e7b7ae6501bf082439935c0a81147a13dbc0cd151
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/mingw-w64.txt,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/mingw-w64.txt,37808,af23297b7d17e8e31817a5d58088de6fdafe34705bb5a7d1d330f08711b31314
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/portable.txt,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/portable.txt,421,d2740852c26ca08b826e6d8a6abc2044ece6aefcab4fcba57706c01eb78a458a
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/test_with_wine.py,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/test_with_wine.py,10009,489d866ef4485af144d3f61f9e67785dd67db65c805c6b9a271bc555743b07ab
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/tools/manifest.rc,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/tools/manifest.rc,28,93549ae7236e1a6b3eaeca8b4b7956cb9482fb04846c27042c1f2927b6ecfcba
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/tools/shaders.c,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/tools/shaders.c,3091,1baafb65ff0accf0daf57e38fbac4cd95ac49a4cc16f73eba7474006f9da4673
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/tools/windres.sh,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/tools/windres.sh,562,c743b1bd6195d08dae93bed728bf6d1893b056a8ed40d3d65920700d0beac069
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/vouy-design.iss,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/vouy-design.iss,2114,02b096994a2bc0b5fd48b4fd923bdc3e335686920f90231f092b09b5239660c7
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/vouy-design.manifest,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/vouy-design.manifest,1680,0836a0580967b4899f8137c7e6e92f4c820da4a834d3631000d0ebcd2b04ac32
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/vouy-design.nsi,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/vouy-design.nsi,5386,477b60d351e3a996d3bf410d05bb134e239544578184c1947cd5af6e0249672b
vouy-design-0.4.0-source-only.zip,vo.uy-design/packaging/windows/wizard.bmp,vouy-design-0.4.0-source-only/vo.uy-design/packaging/windows/wizard.bmp,52574,1a66c1326f884beb41ebee4847cc3f2799c8d7418c0764f1df4a3dd14b7e3792
vouy-design-0.4.0-source-only.zip,vo.uy-design/rust-toolchain.toml,vouy-design-0.4.0-source-only/vo.uy-design/rust-toolchain.toml,87,a28f5dcc5cbeb3fe45425efaf10a4bb1a46cd22b50af04328f394b39a3fd1636
vouy-design-0.4.0-source-only.zip,vo.uy-design/rustfmt.toml,vouy-design-0.4.0-source-only/vo.uy-design/rustfmt.toml,45,cb054722e140cf561daf946064770c2edd5be01c31806fa6d80dd35d2e6a44b8
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/LICENSE-APACHE,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/LICENSE-APACHE,11358,c95bae1d1ce0235ecccd3560b772ec1efb97f348a79f0fbe0a634f0c2ccefe2c
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/LICENSE-MIT,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/LICENSE-MIT,1099,ed52f9df1bc3039c4f722dfed8352993caf3a1fd7c88f3a47619b25f5c6227cb
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/UPSTREAM.md,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/UPSTREAM.md,14915,9df44b55e844225d7acf26bd8ebaf267c98622b6cf64565e0944f7792046905b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/Cargo.toml,366,d5030d01ddb99676da8369370c69665fdb610a04ca61eaa8097e73050bea1eb9
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/board.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/board.rs,57614,391b615bb7a202b0eeb2ecb8aefb338819c261d7784472a20daad560c23c02e8
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/board_blocks.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/board_blocks.rs,18966,f567906f31673bcf39c93b0ba1d63de92d361662d99a48438122e74928435849
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/brush.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/brush.rs,7106,a905f0226d2afcbbb4915ed6180a09bdccbd4b2ec33654899b2842d94f042bbc
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/code.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/code.rs,25949,e84b8c2523da80563e8ab71e2c709f23ef4a05d8443890a80676de9cca953b76
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/comments.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/comments.rs,963,674e0aebdb7023fbc0d24ad5562c72cc056f23c3be737c6990bb37544438a414
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/components.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/components.rs,144587,8c95461a3eac15da86f99fd2d457b3803d61362adce2ef6867f526670518a079
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/dev.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/dev.rs,23828,046bf27619912197bc0f7ed1140386507a97985f3174d93abd4051a0b205281b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/few.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/few.rs,6227,814b9414051db167c3c420d408c1b5482714232486afb13c27c77ca5ffb9253d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/find.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/find.rs,40582,86ec33ec65a848097f4171dac72299a082a7dd94106a01c11acc3f6db3364474
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/geom.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/geom.rs,4193,f253d0e5c50a5ad86dc7eaade57eb3cba3c2efa934cfb09a2539d5f7516e99c3
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/history.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/history.rs,21164,23a3fdfb62c40d43faec3e6fe8473850c3d3bfeb698bbd1abedd82501f376a28
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/lib.rs,21561,e26b8cc9e030cbe6011fa7a92d0cf1f28a217383e4c2797e2179b4d2d7b21ebf
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/library.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/library.rs,2631,396d95e3999e7af34491837e211045b867de33420305a080fc1637820838eb5b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/library_ops.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/library_ops.rs,69605,eb940cbd828b255ddf985304888636b717acc5f92b71dc5ca6b0dc6eb314932c
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/clip.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/clip.rs,20881,f5288a0b8392de89b68e29b521fb7b2faded23c3e4e6f7bb863b8fee83c470a5
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/easing.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/easing.rs,18637,4f8f042a0298877bc030b3c62263271d644e8cac28aa5eb3804e22642f0ff7dc
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/edit.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/edit.rs,37035,9ee603a6de21985d2dc15d96943e7a29c0f74885f76cc1210419eb5e71d2d9b8
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/eval.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/eval.rs,30884,0a9c9274fb328ccb4e23da85c91f9ee0144f2da4e81be47acb3b7e6ba8d9a06f
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/mod.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/mod.rs,8921,60c9dcfa364e511a4191eefb0f17f08fc04ea2a66352bd855b4137d4f83cd52a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/presets.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/presets.rs,17007,5a6dc799be8420949b82590d1cbaa30be74532df78aa4d929b4b231631808ff3
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/track.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/track.rs,15650,f61dfa26d36e38e294ec64067df6462626484ece06cd4ecf7e42842deaf1b89e
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/motion/value.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/motion/value.rs,11312,0f4e003d5abcf4fdade4f94f74301f8201ce6b4fdce4cff71b8a8ec8d40d4dc1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/node.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/node.rs,18803,4f7c795182631ba432f69cfaa448b12745386bf9c7ed98c4a9c17d3f82b32268
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/nodes.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/nodes.rs,9743,519948e19b23b8c38464726ab65e4c655d792580d5682b486f32a2a9eeb60f6d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/order.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/order.rs,1139,9087986973c652c4fcb8c30e7bc4bfa7da58bd47434508b94302a051683c78eb
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/paint.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/paint.rs,15040,34e3ac44101b8d00a953a77b80b4db6079172fd5bdfe13de5a5456fca7613846
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/picture.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/picture.rs,9765,f546c8345fa4e0961f4ffa800e64f4f1ed0c6c23cd141f600817fa5b37fee777
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/prototype.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/prototype.rs,12750,82b45fd4dc5f09b238b10d879a57809d274e191eed743cab3e9a982fd0126996
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/prototype_expr.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/prototype_expr.rs,43230,1e210083d5ebf621a356e95e520c92f214824eafedffd6c529e60cad69706336
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/session.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/session.rs,13775,6a937bdce93baba51dcfe46951dfcef1a4f5f83f73c340776816a04433f07f3b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/settings.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/settings.rs,3335,082718638bb0ecb85acc088e2f74611aab3edf8d20e2be0b96adb34557a10bd8
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/site.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/site.rs,9654,5d52a23d0b4f77b3acc5bd3017454c75e059e22899e699f383fa814fd6a12bf1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/textmodel.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/textmodel.rs,17748,d9d1d0ac93a975f9b93926fa324407b491046b92d19350a1ad50aa7e944655b9
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/variables.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/variables.rs,7469,560250eb2abc90ee436f93f0bd9cb01bcb4bfb92b2e94d4af09f0f998e22a20a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/variables_apply.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/variables_apply.rs,21373,0c6f5a4a932a06c907cb83839aa266db57d6242d5d91aacb2b2bbea975a20f2b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/variables_edit.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/variables_edit.rs,25501,00ba367ff094c296bd3b9c921fffa7fd733407b15a049b8b160032fe310edab9
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/vector.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/vector.rs,79305,87059e8096c70f14c5f6e43542633a8552033f3cd83cecef0f1753e8ffbaa6e6
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/doc/src/vector_fit.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/doc/src/vector_fit.rs,19885,b85ded7271f9c61b7f0ebcfe4844aae789d63b709994c0809830a4822e049dac
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/Cargo.toml,231,d2f965e69e734a6f1acbdf805a96fcf8d2f19bee084f4e468db5039dd7042046
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/components.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/components.rs,34151,f480ec93cf4f7816c0afd7473db8f8765d85c4868cdc68831e0b9eb09da6ff87
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/connect.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/connect.rs,4032,e948cd81590fd97a6a11f3b495d4a8b2da22f4bb457a4d259fc51af177e16c36
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/edit.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/edit.rs,16736,04ca6e52fca18d69dc893f6cf7a9f816873b0bca546ec079f2a4d8acd585e61e
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/follow.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/follow.rs,1118,fc23e07928fbec5a1f88b076f42330c716b2c7b5f0febb4051f7de7886f21721
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/layout.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/layout.rs,43505,45f85ca018e873ccd9c1ca4252a185cfa948102752eb5cb698cb5689113ea8f0
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/lib.rs,271,53442d1ae35569a8410c32d3cc1ee3757804799a03769b5188a0ce768e7bb81a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/resize.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/resize.rs,5367,9087bbed869338dace45e1e2dd7d05b2cb760f31346772dd91b08b8a4811fe1c
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/table.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/table.rs,11625,100438d1da90c0d405d1f2b973d5557e7ec15b3383f7d6a95305c269a1819b52
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/textmeasure.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/textmeasure.rs,28528,d81bf971b8edc0bc3c1155799340cd441dd8f14c27898d945d167a8a009aac3a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/util.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/util.rs,609,9bc102067079abbcda6575f173c228a7a96025574c0e9450a78412b51c02d813
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/engine/src/variables.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/engine/src/variables.rs,11900,a21baede3a312f01010649a99839479b2d3333ba94c57103abddcd30c546f7e5
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/Cargo.toml,528,1e0f5548acde4d7b35dfbe9c660269c4deb9d94057bd7f30b1dccb412bc41f9a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/bounds.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/bounds.rs,8039,deb2e59558d76ef7b20133beefea123a1426beff2d8504441259d87db0e73aee
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/codegen.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/codegen.rs,37107,53596d6fc4002467089805102818f8d65edc783be57a55b1e82b581ec511cf75
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/css.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/css.rs,30466,55dc738dc3aec04b637d371123fe1959da2c9602df9fb6a9809a90c0778293e1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/geo.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/geo.rs,10467,30123930fc394f8b8f6bc0545bac85f02b856d31f0109dd11aced055c919a9e3
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/html.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/html.rs,6071,fe566d1f7ffd0cb156e5271a577705ce2e18e2f1a869cb18418c24b5c615f17c
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/kit.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/kit.rs,31675,d8d2a550fbe4f4d8ec616e787a2318b78e59a7e38ac73b3a144f2901ee169c5d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/lib.rs,7027,60ec19ed88c9b52500010506245aabf9e56f424f543476e21c9ccded59100c0f
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/pdf.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/pdf.rs,51428,200368ebc14e7065ffe6fa10ca7394a0db9e4130a46df1c2cfb9578cd8e53662
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/pdf/file.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/pdf/file.rs,4907,d9e0961fd2fd1c2484fbb7a98afe4fb39f3cc0380e875bbc6565d8efe0cf11c0
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/pdf/font.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/pdf/font.rs,10577,ee0e656b2588fe6d1dbf959cf9d0b68023d2fc9f6ced3f7b6a882f88676e258d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/pdf/tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/pdf/tests.rs,7006,3243df9ec759a9d07253c216191957ec693a0b2c5f1da57def712a661bdb5c5b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/raster.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/raster.rs,8571,470688e2cc00dd8dac7dfa41ac55a63375e8bea8e4299784c0b9f0a79c1227e4
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/react.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/react.rs,9508,7155e8a49fbda1506e7a96f5cd6e8ef5e5daf5a3fd2ec3271d574379f729935e
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/svg.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/svg.rs,67086,0c6a0a13767fda4bff946b112f15e8fb637c52327ec032daf51b948238e550a8
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/tailwind.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/tailwind.rs,23797,1a4ca14f8df6c823dd19fd3dafc7d73a95a8ac4c1297ea1aac822cb061cb8a8d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/text.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/text.rs,3262,2d9d0d2b709e9c7d21579650ceccbe3f823a13f37de1a1c62c3e46cdfe30d1ca
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/export/src/util.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/export/src/util.rs,3973,975754cbbb952387ae3051201468b7f0814205d540b7aeb9a3d0f8e7806bb7f4
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/Cargo.toml,629,40cb76460e91b5ff541d85fea34d33c7fbcc39e4ffdec8205fd8dfdf9f825f95
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/FIELDS.md,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/FIELDS.md,23972,726b48301d0b0453bcbe49d33c6388fb7603596ecc5681cd12aca11139bcc186
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/board.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/board.rs,18654,86f9eff66de99477cd7287c6462512f629af13988ec41aaecf1791290f2a010a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/budget.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/budget.rs,3250,fcb8cae526f6687cf9f009417fa65ccdb67c4efb4fd88a2981fcc702a5b812f7
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/container.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/container.rs,8636,c859ad4ddb857ee08e8547f6284d6a95d907ddca3daee929686f4cf0b5b1f3b4
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/dev.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/dev.rs,2897,6abb7d9a73ba603b7488cdfb080b5beb09fdd60fa05f40bd7c5b292c716f0fa1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/export.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/export.rs,33429,aaa7f644b27031e3dcaec05fdce54a9b34e1883460e0730ce169aa5325f7d3f0
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/fig.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/fig.rs,59423,3cae3c51f72dc89b838911fdf38d13921e8887b2ecef21c52d46f9d149271a73
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/kiwi.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/kiwi.rs,24318,761220d5b852ebc229b20ddff05308532f3d50f4d60d21a4535f04f37595b553
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/lib.rs,1510,c5cdc909fb8f7c18943543a28c0f3297f69ebe56e4c5292d504eb9cad0184558
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/motion.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/motion.rs,27302,ef38b5aa74be83d96c3fc08bb9a487d9326aa455dd5f292d53bff84ac78ced5e
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/proto.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/proto.rs,43074,2cb4ccad3d41ae4c7a356552e5be66bb4892bcfc47ba0e697bbc0b78fe921b4d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/rest_import.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/rest_import.rs,86680,0a02dad867c48599079c7425d87e8f9b4415cab3e61a3c8ffc8ef90a5fa63849
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/svgpath.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/svgpath.rs,12409,5278cc55d1a2cafb14863e3f1bd3b372e5bf21be1a0db54c4b8426e5a17e254f
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/testkit.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/testkit.rs,65531,5211bd9ef8177c37b16bce8b7050aa6bef9066187f786e6a551f0ef2ab0bfd6a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/textfmt.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/textfmt.rs,12097,58ddd4775e4635912397f52104fd1b0e6fd6e60fdf0e07ed50c611d2683875a1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/variables.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/variables.rs,18954,f48cbe24e8d1365a39569330858daccc0220ff543ec1aa7e33943b43a43c4e1d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fig/src/vecnet.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fig/src/vecnet.rs,13224,772d9c78859f0361f59f9fdf93e15b503da9c2b869a7c7bc7d84c2c09f80f287
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/Cargo.toml,566,24ef74ceb6e845f0b4ab530538c375fc05eb408d7d8e4f90400ae3b144bd0f34
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/README.md,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/README.md,776,793629c07c265e40cf5626abae8ecd5f73313ab4ff45210b2a527b550cad0803
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/geist/Geist-Medium.ttf,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/geist/Geist-Medium.ttf,127660,a611cc6c46d5d4276a0a48eaa74515770ef05370ed532110a3e555e1840fdc05
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/geist/Geist-Regular.ttf,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/geist/Geist-Regular.ttf,126048,bcfc822b25d278866568521de92385dc99b40bd2c3e99db954683d54bf600e70
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/geist/Geist-SemiBold.ttf,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/geist/Geist-SemiBold.ttf,127872,a79334bea16e53922ead1025dc56417df7a01870f07727189f85c57a7ecd8fd1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/geist/GeistMono-Regular.ttf,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/geist/GeistMono-Regular.ttf,148516,73abdbd4a4ec5fbe687fe01a6dd4e6113d8586cf70fa8b1649c954241db5a880
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/geist/OFL.txt,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/geist/OFL.txt,4368,930853ee1daa68554d9e35c8a9175affb74f699fad9a5da6ee5ebe76379d9137
vouy-design-0.4.0-source-only.zip,"vo.uy-design/vendor/desigma/fonts/assets/inter/Inter-Italic[opsz,wght].ttf","vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/inter/Inter-Italic[opsz,wght].ttf",906596,acd98e64795781b2058f07b18475e0ecee2a0fe2b42a49e2f9e37d0d6bf66ce6
vouy-design-0.4.0-source-only.zip,"vo.uy-design/vendor/desigma/fonts/assets/inter/Inter[opsz,wght].ttf","vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/inter/Inter[opsz,wght].ttf",876576,29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/assets/inter/OFL.txt,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/assets/inter/OFL.txt,4377,5b9321a4298cfeb6b34354164a1c3afc3db114569984c502b9b35d988fd58c57
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/assets.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/assets.rs,2074,885af751f673f47fdf4eebb10a3fb309ae5f693eff33b10b606aa4fc7f0930c3
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/cache.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/cache.rs,14956,f7960263f4d992d1b7ede63d7a5b47dcf7f93ee738c3bd5dff820c147546524d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/ensure.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/ensure.rs,4559,e565d0132f4510eeff8473ae66ab5ba1d3c793c48e7ca495341095b096e3227b
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/error.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/error.rs,657,3b5285d03a05a4ff6e96ec2bf0692bb02de964a781d8c5222f827e44043bae2a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/fontsource.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/fontsource.rs,9943,b2697fb6fdeec06977a1769c83ecd87a00ddeac2cf97eb2aa9e29e198cb38e88
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/lib.rs,1255,c48aafbf7e9fc5d9bbf9c104d1ef203f26881d0fd98f30c024fcf05fadf835ec
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/request.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/request.rs,1020,574f571e000281477cf5fccebca7626e8e2ef9afa60a7a9d1ba3ac78bac94b4d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/scripts.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/scripts.rs,12033,76f544cb877f768e35a3e982cd464f76d6bd04927ff168f56a11a59f25982c7d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/fonts/src/subst.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/fonts/src/subst.rs,5681,c77296fdafb70ca8cf2eca9918315942c8af756cb4ff215280d212261e6ac161
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/Cargo.toml,862,59eb4520f2347d159dcf5475cb23d7e8215256ad44be4e72d71efb506c5c794f
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/blur.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/blur.rs,30830,0584f1d3105515c4515c6de806eccce83f63960392216178d59313f568925a89
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/board.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/board.rs,26885,40d40c92b50a0e26aaa35e89ae5ac079f703d41dd4cab36fe0c5b4efa4c69025
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/boolean.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/boolean.rs,5782,39a51d7bc5dd1a03a30ba68cd9070fad0707ad31c2a350b0a8f620e5feaeffcb
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/cache.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/cache.rs,4819,af9a2cbfb325e83c3fb634205b7b3ead7a24849b9fc4ef41a65e11fb9c22c870
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/effects.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/effects.rs,10450,96f5501829447ed0f33eb11ea212c684737f5884509c7c18174d1f89c0a35937
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/fx.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/fx.rs,8915,9563254746a78aabe1b3b4e5899263256f5ac34370f934216e2d41b14227ff74
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/geom.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/geom.rs,19624,971592d6a180b47ce9195316fd4bf54dcb931a6fbdc7f9feb70bd46027be2c74
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/index.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/index.rs,29398,5d918db4b0877b83ad13e2d39935a0dfdcab9622226ff9d58a7e3d9976adc8a7
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/lens.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/lens.rs,27837,56d898c6c7592a0d390d8732df776d390e3691f3f14de21d750a179c05a8d58a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/lib.rs,45165,af333fb6d0a53b0f2af4c46f953878b092c16c02e031429efbe2af3d93e69b6d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/outline.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/outline.rs,8045,6871dd8e2ea15434614c0bdcb4e4e442195ab831aeea0ff5f0cb43f3e3e93534
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/paint.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/paint.rs,17208,e653f9a8c251db0a6817e9961338fabef13936c6ebeaad70b9d6b36bfffd3da5
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/parts.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/parts.rs,3807,931d7108bf7bca01cb9d6eb14cf6985e10800dbc8f6adf4a19cc9f349c30768e
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/picture.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/picture.rs,5183,29650d7bc5a1f0e25cc77b5119c358ae2e15f9521f1ca229b335cdb685b109e1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/shadow.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/shadow.rs,10341,c458b0da9db3fb00d7e8302f37ac2c5c7e81f7fa6665c9cccf7131c08a4b5452
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/shadow_tests.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/shadow_tests.rs,7451,1bf7541aaf10d169b2c36479e40212591e919487ea40c87deb81cd84636912fc
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/text.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/text.rs,38155,9938af958285106f340b1f5fa9ddd7642524a08b2aa87e0cb76e7e664e9a4f7d
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/text/flow.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/text/flow.rs,22440,1ca02f54acd84522b5c10106f4e1cf035f71d0bf27da2284d6af349f08001e5a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/text/placed.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/text/placed.rs,5827,7269b2ac9a81398a162edc713da80f1d57dea99fce92f2a0599daee9e1822c56
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/tiles.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/tiles.rs,27348,e5bb9ff0b2f87945cb254223b1a7c565c36f65ec0d40ddc6217c31770d713064
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/vectorops.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/vectorops.rs,30972,c970d9cb16653f68e4b878c3fd49b8e462bbb8dc1808f60c1ff69d4415cd6c3a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/render/src/washi.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/render/src/washi.rs,9021,b97610fe1143f9a162c4c5a41fb525fa4795002043fd5c6bc84ecea33f42ecaa
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/Cargo.toml,790,8e25cca019336e23d98ee86455e85c1857a221487227fd5cfbf9b897eb5370d7
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/src/convert.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/src/convert.rs,31900,86e29c98722e4ee986d49eb8e1261a52beb57083aab1f547f969722d79735267
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/src/effects.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/src/effects.rs,4348,f178c50999f0a5cdb1c01903e26f0df3cc3393980e418e46ea35c6b67c281403
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/src/lib.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/src/lib.rs,11936,23bf5c8b245338715c5bddc1543d81f6a6215078a8cc9e48cd4861e28fe36783
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/src/paint.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/src/paint.rs,4158,dc662e800a553257fa4351e03e23c62980f382f36724c0ca306a576161e6da9f
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/src/scan.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/src/scan.rs,9878,ce811c3fa701301684a778bc567ada042183741f0133a320403c48370331dffa
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/desigma/svg/src/text.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/desigma/svg/src/text.rs,10925,275bf2e7ff49c11814d549cfae554f19e560a6770a0f6ecc4b671350f563ad5e
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/Cargo.toml,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/Cargo.toml,3885,fbe969b343f1c74dc04246677f337b7e0567bcc7a845071e4d300d99b16bbed1
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/LICENSE-APACHE,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/LICENSE-APACHE,10768,752daf2fb234ca4a1fa372c073fe127f44b7b90fd2529ae44273a64f9d53da7a
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/UPSTREAM.md,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/UPSTREAM.md,793,e3e82efe1c0e780df6f5fc7edc09a8b18600949b267607cc8f9e78567611a9bc
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/cosmic_text_system.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/cosmic_text_system.rs,68361,16a15dc87e59ccbed6e6a07eb70ddb8936f202d2fb4bf5254c99561d7c54dafb
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/gpui_renderer_wgpu.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/gpui_renderer_wgpu.rs,401,b51033ac07d187c89c4079f208d3a557c6fff309b1cd403927ce8974e795afa0
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders.wgsl,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders.wgsl,58202,f317ef559b84966b989ca624b20544cfacc3a7406a2c24c31d955059d8281e92
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders_storage.wgsl,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders_storage.wgsl,1644,3a746a8291cfffc4da6023796ed4c6606474824d83b63014a4ef415d67fdd3cf
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders_subpixel.wgsl,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders_subpixel.wgsl,1018,823df95d11a73c4923e04eba01b0b1abba0613aec0afcc94e317438d5019dc60
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders_webgl.wgsl,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/shaders_webgl.wgsl,9008,65e3727f171445cfdab6ebc4ff312ed768ec353e1cfc9b7160bd26b2c1712d88
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/wgpu_atlas.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/wgpu_atlas.rs,38723,20619c77163f02504677c34f7c830df9e5dbdf191a36d5eeb01c7fc2b1846fce
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/wgpu_context.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/wgpu_context.rs,33026,048d0cde6fd8816ec71ca9ab407be2e8d76830ea8fe0e9ad3cb38ee04aeca087
vouy-design-0.4.0-source-only.zip,vo.uy-design/vendor/gpui_renderer_wgpu/src/wgpu_renderer.rs,vouy-design-0.4.0-source-only/vo.uy-design/vendor/gpui_renderer_wgpu/src/wgpu_renderer.rs,121341,92c790c195227ca027ff48f185ff32e46f4ed6a121ea78c1255958caee127e8b
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/build.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/build.zig,941,cfed12cc80da4feb7c79fe7f191d948ef7cc631096c576858b643d3323353d91
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/build.zig.zon,vouy-design-0.4.0-source-only/vo.uy-design/zig/build.zig.zon,218,08b3b8ca70f050c5828526626153776dcfb123d001077cc9d70160321fe04435
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/field.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/field.zig,12586,3a5dcb8762f8e1616be31d67dd37ed45add794f9523c34b1830716613a8dee2e
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/kernel.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/kernel.zig,2578,0a9f1d23c3db8d52e4a4f99f5efcda3484aafed1369c6269b50895ba400557ac
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/lens.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/lens.zig,14857,81242bba5df7754f8bee8334298ed351f3bb64acee8ce7b5066492c64eb7f638
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/pixels.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/pixels.zig,1125,f86696f798bbcaba502b005385a8f52a53c6819b21972e9ed1127c0f71fb2b29
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/rtree.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/rtree.zig,6461,43636cb174b021574e5dc2bc59b2da175dea9a2a22b54f591dba453e2dba6b7e
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/snap.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/snap.zig,6485,e73858585de0fa9ea9d717e115ab13337d51639ec60215eb89c21d9803ca9df0
vouy-design-0.4.0-source-only.zip,vo.uy-design/zig/src/stroke.zig,vouy-design-0.4.0-source-only/vo.uy-design/zig/src/stroke.zig,3034,ba262e2e34d51f0cbe63ff7a1376db66c56ed11525a7fe1a607a230860a1a7ed
```

</details>

End of implementation plan.
