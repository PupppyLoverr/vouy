# Independent source trees

These snapshots are separate from the Vouy build. Use a separate target directory per application. The checks in this branch verify the original Git blobs before compiling. A GitHub source ZIP can omit tests through export-ignore, so use a normal clone for development.

| Project | Entry point | Build notes |
|---|---|---|
| Aevora | [Local productivity suite](aevora-source/apps/aevora/README.md) | Rust workspace, Zig geometry and a temporary profile |
| Dream | [Alternative engine](vouy-dream-work/dream-trial/README.md) | Linux and the pinned external compiler. Use a throwaway HOME and mock providers |
| Video | [Timeline editor](vouy-video-0.2.0-source/VOUY-Video/README.md) | Rust and FFmpeg. The new CI checks the core without packaging |
| Design | [Vector design editor](vouy-design-0.4.0-source-only/vo.uy-design/README.md) | Rust workspace and Zig kernel. Keep independent of design-3d |

Run `python scripts/verify_app_sources.py` at the repository root. Each snapshot is immutable until a deliberate refresh with an updated manifest. Keep app releases and model experiments outside the official Vouy distribution.

## Suite changes

The pristine four ZIP snapshots remain available at d7b52ed on imports/source-archives. The suite branch also includes the Windows fix for rooted media paths in vv-core/src/persist.rs. The verifier pins the revised blob separately. A path like /media/a.mp4 already has a root on Windows. Loading a project must not prepend the current project drive to that path. Ordinary relative paths still resolve beside the project.
The Aevora import tests use valid Windows filename characters for punctuation and link-ambiguity cases. The original files remain in the import commit.
