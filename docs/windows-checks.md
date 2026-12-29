# Windows checks and memory benchmarks

## Windows

Build from the repository root with Rust MSVC and Zig 0.17.1 on PATH. The following PowerShell commands reuse the root target folder.

```powershell
$env:CARGO_TARGET_DIR = "$PWD\target"
$env:CARGO_PROFILE_DEV_DEBUG = "0"
cargo build --locked --manifest-path app/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml
python scripts/test_windows_mcp.py target/debug/vouy-app.exe
```

The MCP check creates disposable profiles, registers a loopback server, discovers a tool, removes the server and confirms rejection of a publicly readable profile. It uses no third-party accounts. External connectors still need an authorized browser login and a real tool call for verification.

In Appearance, choose a wallpaper and set its visibility to 100% to remove the tint. Glass applies a transparent gradient to the chat input. On Windows the optional 160 ms streaming speech pack downloads separately. The interval is a chunk size, not a guarantee of latency or recognition accuracy.

In Providers, install and authenticate the desired CLI and choose Use models. For a custom ACP stdio program, set VOUY_ACP_BIN to its absolute executable path before launching Vouy. Some agents expose their catalogs only after the first session. Use the default model for that session.

For visual verification, check the pet, input bubble and listening pill at 100%, 125% and 150% scaling. Move them across displays and expand and collapse multi-line input. Check that the corners stay transparent and the top left of the main window retains the sidebar toggle.

## Glide on a real desktop

These tests open a small window from `scripts/glide_stage.py`, look at the screen and press real keys and buttons. Use a desktop nobody is working on, with Python and Tk.

```powershell
$env:VOUY_MEASURES = "$PWD\measures"
cargo test --release --locked --manifest-path app/Cargo.toml glide_native -- --ignored --test-threads=1 --nocapture
```

One of them runs for `VOUY_SOAK_SECS`, 60 seconds unless set. Every number goes to `VOUY_MEASURES` with all of its samples. `.github/workflows/checks.yml` runs all of this for each push to a `claude/` branch, together with:

| Script | What it checks |
| --- | --- |
| `scripts/measure_app.py` | Time until the window is there over 31 starts, then processor, memory and handles at rest |
| `scripts/check_windows_install.py` | Install, upgrade from an older setup, open, remove and install again |
| `scripts/check_let_go.py` | A held key goes up when the app is gone, and a person's own key stays |
| `scripts/check_candidate.py` | No archives, experiments or their history in what will be released |

The voice test `spoken_words_are_understood_once_and_soon` speaks commands with Vouy's own voice and measures how long the words take after the last sound. It downloads the speech packs, about 615 MB.

CI computers draw without a graphics card. Their numbers find mistakes and compare versions on the same kind of machine. They say little about a real screen, and nothing about how Windows compares with a Mac.

Results of 2026-12-29, medians with the 95th percentile in brackets. Official is `cc62896`, restored is `a3382a3`, and each app version ran on its own CI computer:

| What | Official | Restored | This version | Mac in CI |
| --- | ---: | ---: | ---: | ---: |
| Window there, first start | 113 ms | 122 ms | 115 ms | not measured |
| Window there, later starts | 69 (74) ms | 61 (111) ms | 73 (83) ms | not measured |
| Processor at rest, share of one core | 78% | 0.2% | 0.5% | not measured |
| Private memory at rest | 67 MB | 47 MB | 47 MB | not measured |
| Pictures of a moving scene each second | no live feed | not measured | 33 | 55 |
| Sending one input | not measured | not measured | 0.16 (0.22) ms | 0.90 (1.29) ms |
| Known command to the other program | not measured | not measured | 0.5 (0.8) ms | 323 (359) ms |
| One step decided until the screen is read again, live view | not measured | not measured | 110 (114) ms | not measured |
| The same without pictures of the screen | not measured | not measured | 82 (95) ms | not measured |
| Target appears until it is pressed | no live feed | not measured | 34 (49) ms | not measured |
| Last sound until the words are there | not measured | not measured | 1025 (1080) ms | not measured |

- The voice row gives the median and the longest of eight spoken commands.
- No target was missed or pressed twice, including 4,320 in a soak of 30 minutes. Memory stayed at 22 to 27 MB there and handles at 291 to 294.
- 60 pictures a second are not shown yet. On the same computer Windows Graphics Capture reached 36 to 42, with older pictures at the 95th percentile. A computer with a graphics card has to show the rest. The number depends on the computer the CI gives out: the same code reached 33, 35 and 58 in three runs. Fetching a second picture while the first is still being copied was tried in one run and taken out again. Copying took 30 ms there instead of 16.
- The processor share at rest is high for the official version because CI draws without a graphics card.
- The Mac of the CI does not pass clicks on to the test window. How the reactions of Windows and Mac compare is still open.

Check by hand, because CI cannot: screens with different scaling, a turned screen, sleep and wake, a locked screen, and unplugging the microphone.

## Measurements

The backdrop test checks the decoded frame size and retention rule across all animation steps. One theme uses 7,526,400 RGBA bytes for twelve frames, 2,508,800 for four, or 627,200 for a still. These counts exclude GPU copies, in-flight work and other process allocations.

A local Windows PowerShell helper check against c3c5991 made 100 read-only mouse position queries after startup. Warm median round-trip time was 1.642 ms before and 1.487 ms after. The original helper failed to exit within two seconds of closing stdin. The modified one exited within that window. One run under load cannot establish an app-wide speedup.

## ADEBench agent memory

The [ADEBench suite](https://github.com/adecubed/adebench/tree/02784f2b66ee4b1632850fd0142fa6c64c5ccaac) exercises memory retrieval, updates, time and abstention. The local adapter uses a fresh in-memory SQLite database, the real memory tool and synthetic data. It passes explicit dates and entity/attribute metadata as tags and returns the tool text unchanged. No model, persistent profile or remote service participates. The adapter imports fixtures directly, bypassing the conversational consent step. This measures memory alone.

| Set | Retrieval | Updates | Time | Abstention | Total | Passed / failed / skipped |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Quick | 18.8 | 10 | 8 | 10 | 46.8 / 55 | 17 / 3 / 1 |
| Public2 | 25 | 10 | 8 | 10 | 53 / 55 | 43 / 1 / 1 |

Both sets were used during development. Neither is a held-out result. The 45 points outside Core were excluded. Some facts lack event dates. Quick also reported a stale version and expected a phone number absent from the imported world. Both runs skipped machine-signed episodes and warned about unavailable update traces.

To reproduce, build the tests above, set ADE_ROOT to the checked-out ADEBench directory at the linked commit and run from Vouy's root. Use the test executable path printed by Cargo if the target layout differs.

```powershell
$env:PYTHONPATH = "$PWD\scripts"
$env:PYTHONUTF8 = "1"
$env:VOUY_MEMORY_TEST_EXE = (Get-ChildItem target/debug/build/vouy-app*/*/out/vouy_app-*.exe | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
& $env:VOUY_MEMORY_TEST_EXE --exact backdrop::backdrop_frame_budget --nocapture
Push-Location $env:ADE_ROOT
try {
    foreach ($set in "quick","public2") {
        $env:ADEBENCH_SET = "sets/$set"
        python -m adebench --adapter vouy_ade:Vouy --sections door updates time abstention --cases "sets/$set/cases" --history "$env:TEMP\vouy-results-$set" --no-sandbox-test
    }
} finally {
    Pop-Location
}
```
