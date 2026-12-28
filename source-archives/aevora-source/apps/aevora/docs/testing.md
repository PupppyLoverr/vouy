# Testing

```sh
cargo test --workspace                       # everything below except the last three rows
cargo test -p core-model                     # the model only, a few seconds
cargo test -p desktop                        # the window, without a screen
cargo run --release -p geometry --example bench
cargo run -p core-model --example garden -- <new folder>    # a small workspace around today, to look at every view
```

| Layer | What is tested | How |
| --- | --- | --- |
| Geometry | Every Zig loop gives the same result as plain Rust, with thousands of made-up canvases | `crates/geometry` |
| Model | Saving, damage and recovery, undo, recurrence and clock changes, search, import and export, canvas operations, layouts | `crates/core`, no window and no fixed time zone |
| Agents | Grants, refused requests, conflicts with a person, the MCP protocol over a real pipe | `crates/bridge` |
| Window | The real app is started in a scratch workspace and used by its accessible names: click, type, press keys. Then the workspace is read, closed and opened again. | `crates/desktop`, with `egui_kittest` |
| Look | The same tests write pictures to `target/shots`. A person looks at them; they are not compared by the computer, because fonts and rounding differ between machines. | `testing::shot` |
| Crashes | A program that changes a workspace is killed at random moments, and nothing that was saved may be gone afterwards | `scripts/crash.sh 100`, about two minutes for 300 kills |
| Vouy | A real Vouy engine starts the real program and uses it | `scripts/e2e-vouy.sh`, needs a Vouy build |
| Window on a screen | Starts, takes input, stays idle, saves | By hand or with `xdotool` on a virtual screen |

## Rules

- A test is named after what must be true, in words.
- Tests never use the real workspace or the real config. Tests of the model get the zone and the date passed in. Tests of the window use today's date, because the app does.
- A bug gets a test that fails before the fix.
- A test that fails is a bug or a wrong test. It is never skipped to get a green run.
- The few tests marked `ignored` check nothing. They measure time or draw pictures of whole pages, and are run by hand by their name: `cargo test --release -p desktop -- --ignored --nocapture canvas_speed`.

## Write a test for the window

```rust
#[test]
fn a_typed_line_becomes_a_task() {
    let mut harness = testing::app("capture");
    harness.run();
    harness.get_by_label("Quick capture").focus();
    harness.run_steps(2);
    harness.get_by_label("Quick capture").type_text("Water the ferns tomorrow !high #home");
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state().shell.ws.tasks.items()[0].title, "Water the ferns");
}
```

Use `run_steps`, not `run`: `run` waits until nothing moves.
