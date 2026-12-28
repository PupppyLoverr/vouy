# Third-party notices

Aevora itself is under AGPL-3.0-or-later. It contains work by others:

| What | Where | License |
| --- | --- | --- |
| Geist and Geist Mono, by Vercel | `crates/desktop/assets/fonts` | SIL Open Font License 1.1 |
| Hugeicons free set | `crates/desktop/assets/icons` | MIT |
| Vouy's icons, by the same owner; most are Hugeicons | `crates/desktop/assets/icons` | As Vouy |
| Rust libraries | `Cargo.lock` | MIT, Apache-2.0, BSD, ISC, Zlib, Unicode and similar |

The texts for the fonts and icons are in `crates/desktop/assets/licenses`. The texts of all libraries that end up in the program are collected by

```sh
node scripts/licenses.mjs target/third-party.txt
```

and the scripts in `packaging` put them into every package.

The look follows Vouy, which this repository contains. No code, icons, name or artwork of Quiet, which Vouy started from, was copied into Aevora.
