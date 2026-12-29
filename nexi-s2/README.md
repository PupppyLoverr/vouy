# Nexi-S2 | Experimental Glide integration

This branch only observes. Glide retains control of every action. The optional `nexi-shadow` feature evaluates the visible control list with a local model and reports the candidate index, action class, confidence and elapsed time to stderr. It never sends a prediction to the desktop driver. The default build excludes this adapter.

Use a trusted local checkpoint with `NEXI_S2_MODEL` set before starting the app. Run `cargo run --locked --manifest-path app/Cargo.toml --features nexi-shadow` from the repository root. A missing checkpoint disables scoring. Use synthetic tasks and a disposable profile. The bundled test model is a parity fixture only. Keep this branch out of releases.

Run `cargo test --locked --manifest-path nexi-s2/Cargo.toml` for runtime parity and `cargo test --locked --manifest-path app/Cargo.toml --features nexi-shadow nexi::` for adapter checks.

## Historical donor notes

The following description and performance numbers refer to the donor implementation at 8a931af. They are not measurements or execution behavior of this branch.

# NEXI-S2 — real-time computer-use decision model

**A 1.9M-parameter decision brain that answers "which control next?" in
single-digit milliseconds — no GPU, no network, under 10MB of memory.**

NEXI-S2 is purpose-built for computer use. Where a generalist LLM needs a
cloud round-trip and seconds per step, S2 reads the accessibility tree you
already have and scores every actionable control in **~3.5ms mean (PyTorch,
8 CPU cores) / low-single-digit ms native**. It is the fast path in Glide:
confident decisions never touch a cloud model; everything else falls back
to the general planner exactly as before.

## What it is

- **Option-attention scorer**, not a text generator. Given a goal plus the
  typed candidates from a screen's accessibility tree, it produces a
  probability per candidate plus a calibrated **abstain** score — the
  crucial computer-use capability: knowing when *nothing* on screen serves
  the goal instead of clicking something wrong.
- **Tree-first, vision as fallback.** S2 never needs pixels. Screenshots
  remain available for the cases trees can't cover.
- **1,918,722 parameters**, 7.7MB fp32 export, runs in **well under 1GB RAM**
  end to end (runtime footprint is the weights plus a few MB of activations).
- **Zero-dependency pure-Rust runtime** in this crate: no torch, no ONNX
  runtime, nothing to install. `cargo test` proves bit-level parity with the
  reference PyTorch implementation on fixed fixtures.

## Measured, not claimed

| metric | value | how measured |
|---|---|---|
| choice accuracy (held-out) | 98.7% | 1,500-row held-out synthetic split, disjoint seed |
| abstain precision / recall | 1.0 / 1.0 | same split |
| calibration (ECE) | 0.016 | same split |
| hard bench accuracy | **83.7%** | 43-task real-element bench (hand-built DOM trees, incl. hard paraphrase discrimination, dense scenes, abstain and safety-gate tasks) — vs 67.4% for S1-v2, 65.1% for S1-v1 — final measured run 36/43 passed |
| decision latency | **3.5ms mean, 4.8ms p90** | in-loop on the same 43-task bench, 8-core CPU, no GPU |
| pure inference latency | 3.5ms mean | batch-1 microbench, 20-candidate scenes |
| model file size | 7.7MB | fp32; the RAM budget claim has 100x headroom |

Honest limits, in the open:

- Training data is **synthetic**; the hard bench is hand-built. "Best out
  there" is a latency claim with measurements behind it, and an accuracy
  claim that still needs an OSWorld-class public harness run — scoped
  honestly in the benchmark doc.
- S2 picks **elements, not text payloads** — it decides *which* field, not
  *what* to type. Typing content stays with the planner.
- Failures concentrate in hard paraphrase discrimination (e.g. "likes" vs
  comments) and over/under-abstention at decision boundaries.

## The speed case vs cloud computer-use agents

| | cloud VLM agents (e.g. OpenAI CUA) | Glide + NEXI-S2 |
|---|---|---|
| perception per step | screenshot (pixels, upload) | accessibility tree (local) |
| decision per step | large model, network round-trip — seconds | **~3.5ms local** |
| offline | never | yes, always |
| memory | n/a (cloud) | <10MB model footprint |

Per-step decision latency is **2–3 orders of magnitude** lower. End-to-end
task time still includes observation, actuation and the planner for hard
steps — S2 removes the per-step decision bottleneck, not physics.

## Usage

```bash
cargo build --release
./target/release/nexi-s2 nexi-s2.bin "save the document" \
  '[{"id":"menu-file","action":"click","label":"File menu"},
    {"id":"mi-save","action":"click","label":"Save"},
    {"id":"mi-print","action":"click","label":"Print..."}]'
# {"choice":1,"candidate":"mi-save","abstain_prob":0.00,"abstained":false,...}
# exit code 2 = abstain (scriptable)
```

As a library: `nexi_s2::Model::load_file(path)` then
`model.decide(goal, &[("click", "Save"), ...])`.

## Layout

- `src/lib.rs` — zero-dependency inference runtime (embedding, pre-norm
  transformer encoder, masked mean pooling, option attention, abstain logit;
  parallel candidate encoding over std threads)
- `src/main.rs` — CLI wrapper
- `tests/parity.rs` + `tests/parity_fixtures.json` + `tests/test-model.bin` —
  fixture proof that Rust inference matches the reference PyTorch model
- Training code, data generators and the export tool live in
  [NEXI-Models-Drivers](https://github.com/PupppyLoverr/NEXI-Models-Drivers)
  and the weights are published at
  [nexiloopofficial/nexi-s2](https://huggingface.co/nexiloopofficial/nexi-s2)

## How Glide uses it

`app/src/nexi.rs` converts the live scene into candidates (AX role → action
vocabulary), asks the decider, and fast-paths a click only when the model
neither abstains nor dips below a measured confidence floor. Two consecutive
fast-path failures disable it for the rest of the task. Everything else —
typing, ambiguous screens, unfamiliar goals — falls back to the general
planner, with vision as its fallback. The latency win is per-step and
compounds across a task; the safety posture is unchanged because fast-path
clicks pass through the same confirmation gates.

## Routing experiment

`app/src/nexi_route.rs` exists only in tests of the `nexi-shadow` feature. The
model may propose one click before the planner is asked. It writes the line a
planner would write, so Glide's own policy, questions and Stop apply. A proposal
needs an allowlisted control with a unique name. A click that changes nothing
turns the router off, and the planner goes on without repeating it.

    cargo test --locked --manifest-path app/Cargo.toml --features nexi-shadow nexi

The fixture model has no trained accuracy, so these tests say nothing about how
often a real checkpoint picks the right control. No release may contain this.
