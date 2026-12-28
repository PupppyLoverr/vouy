# The Zig part

`crates/geometry/zig/geometry.zig` holds the few loops that go over every object on a canvas. They run on each frame of a
pan, a drag or a lasso, with up to 50 000 objects. Everything else is Rust.

## What is in Zig and why

A canvas keeps its boxes column by column: all left edges, all top edges and so on. The Zig loops read eight boxes at a
time with `@Vector` and have no branch that depends on a single box, so their speed does not depend on what is found.
`@Vector` works in stable Zig for every processor we build for. The same in Rust needs unstable features or one version
per processor.

| Function | Called by | What it does |
| --- | --- | --- |
| `aevora_abi_version() -> u32` | a test | The version of this boundary, now 2. |
| `aevora_touching(columns, view, out) -> usize` | `Rects::touching` | Writes the slots of all boxes that share at least an edge with `view`, in ascending order. Returns how many. |
| `aevora_snap(columns, moving, limit, skip, skip_len, out)` | `Rects::snap` | On each axis, finds the line of another box that is closer than `limit` to a line of `moving`. Lines are the two edges and the middle. |
| `aevora_push(from, x, y, len, soft, out_x, out_y)` | `organic` | For each place, adds up `weight * away / (distance² + soft)` over all points. |

`organic`, the layout that pulls linked things together, is written in Rust around `aevora_push`. That sum is 35 to 60 %
of its time and the part that eight lanes speed up. The rest follows links, sorts and pushes boxes apart one pair at a
time. There is nothing for lanes to do there, so it stays in Rust.

## The boundary

- The only Rust file that calls Zig is `crates/geometry/src/ffi.rs`. It is also the only file with `unsafe`.
- Rust owns all memory. Zig allocates nothing, keeps no pointer after a call and has no global state. All functions can
  be called from several threads at once.
- Everything is passed as a pointer and a length. Rust takes the length of the shortest column, so a pointer is always
  good for the length that comes with it.
- `out` of `aevora_touching` has room for one `u32` per box. Zig writes at most that many and may
  write scratch values behind the last result, still within that room.
- `skip` is sorted. If it is not, some slots are not skipped. Nothing worse happens.
- Boxes have `x0 <= x1` and `y0 <= y1`. A box of NaN is never found.
- Zig has no `unreachable` and no assertion on input. If it is ever wrong itself, the checked build stops the process
  with a trap. It never unwinds into Rust.
- Structs are `extern struct` in Zig and `repr(C)` in Rust. A change to one of them, or to a function, raises
  `aevora_abi_version` and the number in the test `both_sides_agree_on_the_version`.

## How it is built

`crates/geometry/build.rs` runs `zig build-lib` and links the result into the crate as a static library of about 11 KB.

- Zig 0.17 or newer has to be on the `PATH`, or `ZIG` has to hold its path. If it is missing or too old, the build stops
  and says so in one line.
- The target comes from cargo: Linux (gnu and musl), macOS and Windows (gnu and msvc) on x86_64 and aarch64. Anything
  else is refused.
- The processor is `baseline`, so the program runs on every machine of that architecture. On x86_64 that means SSE2.
- `opt-level = 0` builds with safety checks (`-O safe`), everything else without (`-O fast`).
- The cache, about 40 MB, is in cargo's `OUT_DIR`. Nothing is written to the home folder, and builds in parallel do not
  meet.
- No libc and no Zig runtime are linked. `lto = "fat"` works, but does not reach into the Zig code.

## How it is tested

`cargo test -p geometry` runs all of it:

- The Zig tests at the end of `geometry.zig`. To run only these: `zig test crates/geometry/zig/geometry.zig`. The first
  run takes some seconds because Zig compiles its test runner.
- `touching` and `snap` against plain Rust from `crates/geometry/reference.rs`, on about 2000 made-up canvases
  of 0 to 5000 boxes with leftovers after the last full eight, shared edges, equal distances and coordinates of a
  billion. Results have to be equal.
- `aevora_push` against plain Rust on 22 sets of 0 to 1000 points. The sums may differ in the last digits, because eight
  lanes add in another order.

`reference.rs` is not part of the program. Only the tests and the bench use it.

## How fast it is

`cargo run --release -p geometry --example bench` prints this table. Times are microseconds, the median of 301 runs that
take turns with 64 views. "Without branches" is the fastest plain Rust we could write for `touching`.

| Loop | Boxes | Zig | Rust | | Rust without branches | |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| touching, one screen | 1 000 | 1.0 | 5.7 | 5.7x | 1.8 | 1.8x |
| touching, half of the canvas | 1 000 | 1.1 | 7.3 | 6.4x | 1.8 | 1.6x |
| touching, all of it | 1 000 | 1.1 | 3.0 | 2.6x | 1.8 | 1.6x |
| snap | 1 000 | 3.0 | 22.6 | 7.5x | | |
| push, 16 places | 1 000 | 9.6 | 34.0 | 3.6x | | |
| touching, one screen | 10 000 | 10.5 | 46.6 | 4.4x | 18.5 | 1.8x |
| touching, half of the canvas | 10 000 | 10.7 | 75.4 | 7.1x | 18.2 | 1.7x |
| touching, all of it | 10 000 | 10.8 | 29.5 | 2.7x | 17.5 | 1.6x |
| snap | 10 000 | 17.8 | 159.7 | 9.0x | | |
| push, 16 places | 10 000 | 95.3 | 361.5 | 3.8x | | |
| touching, one screen | 50 000 | 72.6 | 261.2 | 3.6x | 99.2 | 1.4x |
| touching, half of the canvas | 50 000 | 71.7 | 411.5 | 5.7x | 98.1 | 1.4x |
| touching, all of it | 50 000 | 72.0 | 163.1 | 2.3x | 105.5 | 1.5x |
| snap | 50 000 | 82.5 | 832.8 | 10.1x | | |
| push, 16 places | 50 000 | 482.8 | 1803.1 | 3.7x | | |

`organic` took 9.5 ms for 100 linked bodies, 47 ms for 500 and 171 ms for 2000.

Measured on 24 December 2026 on a virtual machine with 4 cores of an Intel Xeon at 2.80 GHz (family 6, model 85), Linux
6.18, rustc 1.97.0 and Zig 0.17.1, with nothing else running.

What the numbers say:

- Every loop is clearly faster in Zig than the plain Rust one, so all three stay.
- About half of the gain in `touching` comes from leaving out branches, which Rust can do too. The other half needs the
  lanes.
- With 50 000 boxes the four columns no longer fit into the second-level cache and memory sets the pace. Even so a pan
  spends less than a tenth of a millisecond here, out of 8 for a frame at 120 Hz.
