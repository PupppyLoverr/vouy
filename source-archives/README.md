# Independent source trees

These snapshots are separate from the Vouy build. Use a separate target directory per application. The checks in this branch verify the original Git blobs before compiling.

| Project | Entry point | Build notes |
|---|---|---|
| Aevora | [Local productivity suite](aevora-source/apps/aevora/README.md) | Rust workspace, Zig geometry and a temporary profile |
| Dream | [Alternative engine](vouy-dream-work/dream-trial/README.md) | Linux and the pinned external compiler. Use a throwaway HOME and mock providers |
| Video | [Timeline editor](vouy-video-0.2.0-source/VOUY-Video/README.md) | Rust and FFmpeg. The new CI checks the core without packaging |
| Design 0.5.0, the latest | [Vector design editor](vouy-design-0.5.0/README.md) | Rust workspace and Zig kernel. Keep independent of design-3d |
| Design 0.4.0 | [Earlier version](vouy-design-0.4.0-source-only/vo.uy-design/README.md) | Rust workspace and Zig kernel. Keep independent of design-3d |

Run `python scripts/verify_app_sources.py` at the repository root. Each snapshot is immutable until a deliberate refresh with an updated manifest. Keep app releases and model experiments outside the official Vouy distribution.
