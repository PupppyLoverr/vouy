# Where this code comes from

These two crates are copies from [zeron](https://github.com/zeronsh/zeron), commit `77a11ca`, licensed MIT. See `LICENSE`.

| Here | Upstream |
| --- | --- |
| `harness` (`zeron-harness`) | the crate that starts coding agents and reads what they say |
| `proto` (`zeron-proto`) | the types it uses |

## Changes

Left out
- Everything that reads or changes accounts: sign-in, tokens, credentials and plan limits. Each agent keeps its own sign-in.
- Voice, the stand-in agent, and all types of `proto` that only zeron's server and clients use.
- The tests. `crates/agents/tests` has ours.

Added
- `RunRequest::design_only` takes every tool but those of our server away from an agent, and refuses what it asks for beyond them. `locks_to_design` lists the agents for which this is proven by `crates/agents/tests/lock.py`: Claude Code, Codex, OpenCode, Pi and Grok.
- `HarnessId::Vouy`, which runs `vouy acp`.
- `install::shown_command` tells what an installation would run.

Changed
- Folders are `~/.vouy-design/...` in place of `~/.zeron/...`.
- Instructions stand in `<instructions>` in the first request to an agent without a place of its own for them.
- Clippy is off for these crates, so that the copies stay close to upstream.
