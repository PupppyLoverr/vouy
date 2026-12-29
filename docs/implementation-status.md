# Windows integration report

## Branches and review boundaries

| Branch | Contents |
|---|---|
| [integration/vouy-suite](https://github.com/PupppyLoverr/vouy/tree/integration/vouy-suite) | This combined review branch contains the plan, Windows work and all four app folders. Keep it out of production |
| [windows/glide-parity](https://github.com/PupppyLoverr/vouy/tree/windows/glide-parity) | Code-only candidate based on official cc62896. Release checks reject app snapshots and Nexi dependencies |
| [imports/source-archives](https://github.com/PupppyLoverr/vouy/tree/imports/source-archives) | Exact copies of all 3,341 files across four ZIPs in four folders, source manifest and standalone CI |
| [experiment/nexi-s2](https://github.com/PupppyLoverr/vouy/tree/experiment/nexi-s2) | Separate decision model, checkpoint validation, opt-in observation and synthetic routing tests |

Both main branches remain unchanged during implementation. The fork main contains all commits through official cc62896. The production candidate avoids the archive tree. Never merge the combined review branch or the experiment as the official release.

## Progress by phase

| Phases | Implementation | Remaining evidence |
|---|---|---|
| 00–03 | Verified upstream, preserved working copy and patch, built clean control, ran 30 baseline Glide/voice-related tests successfully | One ignored case. Mac baseline timings outstanding |
| 04–06 | Preserved four complete ZIP trees. Added isolated CI and bit-for-bit verification. Windows path, timestamp and fixture changes appear only on the combined suite | Native installer and app UI checks remain separate from core tests |
| 07–10 | Combined upstream live engine with provider, offline CLI, dictation, MCP, ACL, UIA, memory, idle and saved overlay edits. Resolved the nine donor conflicts. See [dispositions](implementation-ledger.csv) | Retained current Swift implementations. No automatic replay of recorded commands on a changed screen |
| 11–14 | DXGI duplication and reusable staging texture for one display. Virtual desktop GDI fallback for multi-monitor or unsupported displays. BGRA frame exchange, local OCR cache, JPEG preview, visual settling and local reflexes. Added held controls, relative motion, cancellation and focus checks | Target periods are 16.67 ms and 33.33 ms respectively. Actual sustained FPS is unmeasured. A display geometry change stops the current feed. Restart capture after reconfiguration |
| 15–17 | Existing GPUI panel and speech logic retained. Added task progress, explicit resume from saved context, window capture exclusion, permission shutdown and shortcuts. Only actions are described to the next planner, with typed payloads redacted from the new step log | Verify mixed DPI hardware, microphone accuracy, missing OCR language packs, sleep/wake and resource usage in a prolonged session |
| 18 | Experimental branch only. Runtime checks reject invalid checkpoint sizes, shapes and non-finite parameters. Local candidate logic rejects ambiguous names. The synthetic desktop test checks one approved choice and blocks stale, canceled or repeated proposals | A licensed trained checkpoint and held-out accuracy review are required before considering any future action dispatch. No real input is sent by the model |
| 19–20 | Windows tests and isolated pixel benchmark below. Added release checks, a Windows MCP workflow step and standalone build jobs | Real Mac comparison, true event-to-visible-response percentiles, upgrade and rollback drill outstanding |
| 21–24 | Candidate and suite pushed for branch-first review. Signing, review and promotion remain separate | No production merge, tag, installer publication or update feed change |

## Glide panel controls

This maps the event types emitted by `app/apple/glide_hud.swift` to the GPUI Windows paths in `app/src/view_glide.rs` and `app/src/glide_pill.rs`. This is a source audit. A human still needs to test the controls with a microphone and keyboard on a real display.

| Mac event | Windows path | Acceptance check |
|---|---|---|
| new_chat | Pill menu calls new_glide_chat | Previous task stops and the draft resets |
| model | Pill selection calls pick_glide_model | Reopen and verify the model ID |
| toggle_mode | Thinking and Instant controls update thinking_mode | Switching mode keeps the selected model |
| toggle_voice | Wave control calls switch_glide_voice | Start listening and stop on the next press |
| dictation | Dictate and Done call toggle_glide_draft | Speak a command as text, finish, edit, then explicitly send. Finishing turns listening off |
| submit | Composer calls send_glide, then send_glide_text | During dictation the first submit finishes editing speech without sending |
| confirm | Permission card calls answer_glide | Decline has no side effects on the target |
| pick | Answer rows call pick_glide_answer | One selection produces one reply |
| stop | Pill invokes stop_glide_run and the page can stop_glide | Cancel during a drag and verify controls are released |
| close | close_glide_hud | Stop capture and close the floating UI |

## Evidence and limits

- The first Windows test pass found a provider-rail styling violation. The Windows candidate run at a3382a3 passed 542 tests with zero failures and 10 ignored. The ignored set includes opt-in benchmark and interactive cases.
- The Windows desktop Zig suite passed all 14 tests. The isolated capture harness received live frames and stopped successfully for 100 consecutive cycles. It retained no image files.
- A clean native rebuild resolved the profile and persistence smoke-test failures seen with reused artifacts. The Windows MCP fixture passed add, list, show and remove checks and refused the deliberately shared profile. The desktop session fixture restored both replies after restart. Use different target directories across worktrees.
- The optimized 1920 × 1080 color search found the intended synthetic target in 30 measured iterations after five warm-ups. Median 3.35 ms and p95 4.096 ms. This excludes frame delivery, input injection and UI response. It cannot establish Mac parity.
- [Windows debug timing data](glide-windows-debug.csv) includes five warm-ups followed by 30 successful moving-target trials under concurrent build load. The median was 118.588 ms, p95 was 184.474 ms and the slowest was 626.028 ms. A first trial exposed a one-pixel center shift across color changes on the scaled display. The harness now allows two pixels. These are elapsed times from the draw request. The first acknowledgement means Tk submitted the draw. Glide reads a real frame, locates the red square, requests a private Tk event and detects the green response in a subsequent frame. This measures neither hardware presentation timestamps nor OS input injection. No screen image is saved. Treat the result as a functional check. Measure optimized builds on matched hardware before claiming parity.
- Run the additional test from the combined checkout with Python and Tk installed using `cargo test --release --locked --manifest-path app/Cargo.toml live_target_latency -- --ignored --nocapture`. Use an isolated desktop with screen capture enabled, leave the test window unobscured and keep separate build directories. The test never moves the system pointer. The test helper and raw CSV live on the suite branch only.
- Raw search samples in microseconds: 3349, 3459, 3298, 4084, 3352, 3360, 3340, 3375, 3338, 3328, 3301, 3509, 3355, 4096, 3361, 3343, 3478, 3331, 3289, 3184, 3200, 3531, 3273, 3222, 3359, 3469, 3292, 4598, 3335, 3404.
- [Standalone verification](https://github.com/PupppyLoverr/vouy/actions/runs/52411223244) passed the integrity check, all three Linux Rust core jobs and the Dream build at the pinned compiler revision. [Updated suite checks](https://github.com/PupppyLoverr/vouy/actions/runs/52412751821) passed after the Aevora fixture changes. [Expanded matrix](https://github.com/PupppyLoverr/vouy/actions/runs/52413330050) adds Windows core tests for all three Rust apps.
- Windows Video's save/reopen test originally rewrote an absolute Unix media path on Windows. Its targeted regression passed after preserving rooted paths. Two Windows Aevora tests attempted unsupported filename characters. The updated fixtures exercise legal punctuation. A history test now compares against its saved timestamp instead of reading the clock twice. All 407 Aevora core tests passed locally.
- Design initially failed on a 16-digit version timestamp outside Windows FILETIME. Checked conversion now preserves the future-time fallback to modification dates. All 645 Design tests passed on Windows. [Updated app matrix](https://github.com/PupppyLoverr/vouy/actions/runs/52415113259) covers the five revised files. [All eight jobs passed](https://github.com/PupppyLoverr/vouy/actions/runs/52414475659) before the last Aevora test-only change. The import branch retains every original byte. The suite pins five updated digests and checks 3,336 unchanged files against the original manifest.
- Nexi-S2 at eaf771f passed three runtime and five isolated adapter tests. Full desktop integration and model precision remain unverified.
- [Initial packaging](https://github.com/PupppyLoverr/vouy/actions/runs/52410052041) and [candidate packaging](https://github.com/PupppyLoverr/vouy/actions/runs/52413032735) are build checks only. The [latest candidate build](https://github.com/PupppyLoverr/vouy/actions/runs/52415487542) includes the Windows dictation control at a3382a3. Review final status and artifact hashes before any future release.

## Reproduction

Use the code-only checkout for Windows tests. Select the matching MSVC toolchain and Zig 0.17.1. Run the interactive checks only on an authorized test desktop. Run the isolated app verifier from the suite checkout.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
$env:VOUY_ZIG_TARGET = 'x86_64-windows-msvc'
cargo test --locked --manifest-path app/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml capture_lifecycle -- --ignored --test-threads=1
cargo test --release --locked --manifest-path app/Cargo.toml moving_target_latency -- --ignored --nocapture
zig test src/desktop/desktop.zig -lc -luser32 -lkernel32 -lgdi32 -lole32 -loleaut32 -luuid -lshell32 -ladvapi32
cargo build --locked --manifest-path app/Cargo.toml
python scripts/test_windows_mcp.py target/debug/vouy-app.exe
python scripts/check_desktop_session.py target/debug/vouy-app.exe
python scripts/check_candidate.py
```

Use the existing [release and rollback plan](implementation-plan.md#release) after testing the exact intended SHA. Any unresolved test failures or missing approval keep production on its existing release.
