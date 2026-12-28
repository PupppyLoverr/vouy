# Aevora

A quiet place for your notes, tasks, calendar and ideas, as a native desktop app. Everything is in ordinary files on your computer. The canvas is a real document that you and your AI agents can work on together.

> "Aevora" is a working title that other products use too. See [limitations](docs/limitations.md#the-name).

## What it does

- **Home**: today, with what is late, what is planned, the events, the journal and the free time that is left.
- **Tasks and projects**: planned and last days, hours, lengths, priorities, tags, steps and a timer, as a list, a board, a week or a matrix. Type "call the plumber friday !high #home" and it understands.
- **Notes and documents**: Markdown files with checklists, tables, images and links to each other, saved views, and earlier versions of each page.
- **Calendar**: day, week, month and an agenda, with your tasks between the events. Events that repeat, reminders, time zones, `.ics` import and export.
- **Canvas**: an endless board with cards, stickies, shapes, images, connectors, groups and mind maps. Turn anything on it into a task or a note.
- **Agents**: Vouy or any other MCP host can read and draw on a canvas, within limits you set. Off until you turn it on.
- **Search**: everything, from one shortcut.

It is written in Rust with a small Zig library for geometry, and draws its own window. There is no browser inside, no account, no telemetry, and it makes no network requests.

## Run it

You need [Rust](https://rustup.rs) 1.95 or newer and [Zig](https://ziglang.org/download/) 0.17 or newer. [Building](docs/building.md) names the system libraries for Linux.

```sh
cd apps/aevora
cargo run --release -p desktop
```

Your files go to `Documents/Aevora`. To try it without touching them:

```sh
AEVORA_WORKSPACE=/tmp/aevora AEVORA_CONFIG_DIR=/tmp/aevora-settings cargo run --release -p desktop
```

To make a package, see [packaging](docs/packaging.md). Aevora is tested on Linux. The Windows program has been tried only under Wine, and the macOS one not at all.

## Learn more

| | |
| --- | --- |
| [Features](docs/features.md) | What each part does, with all shortcuts |
| [Storage and privacy](docs/storage-and-privacy.md) | Where your data is, backups, what is never sent |
| [Agents and Vouy](docs/integration.md) | Connecting, permissions, the API |
| [Canvas](docs/canvas.md) | The data model and file format |
| [Known limitations](docs/limitations.md) | What it cannot do |
| [Architecture](docs/architecture.md), [decisions](docs/decisions.md), [Zig](docs/zig.md) | How it is built and why |
| [Building](docs/building.md), [testing](docs/testing.md), [packaging](docs/packaging.md) | For developers |
| [Design](docs/design-system.md) | Colors, type, spacing, components |
| [Performance](docs/performance.md) | Measured size, memory and speed |
| [Roadmap](docs/roadmap.md) | What comes next |

## License

AGPL-3.0-or-later, like Vouy. Fonts, icons and libraries keep their own licenses, see [third-party notices](THIRD_PARTY.md).
