# Implementation plan

The order the work follows, set after the [audit](audit.md) and written down while phase B was being built. It follows what depends on what. Each phase ends with something that runs, with tests, and with a local commit.

| Phase | What is done at the end |
| --- | --- |
| A. Audit | What Vouy is built from, how its MCP client behaves, what Quiet does and under which license, whether the name is free, which UI framework fits |
| B. Foundation | A window that opens, design tokens, the workspace folder with safe writes, the Zig library, tests for all of it |
| C. Daily work | Notes, documents, tasks, projects, calendar, search and Home on real files |
| D. Canvas | Unbounded board, connectors, groups, mind maps, layouts, journal and recovery |
| E. Agents | Typed canvas operations, grants, history, undo, and a tested connection to Vouy |
| F. Finish | Bug hunts, measurements on a release build, packages, documents |

## Rules for every phase

- Nothing outside `apps/aevora` changes. Vouy must build as before.
- The model comes before the view, with tests that need no window.
- A part counts as done when it was used the way a person uses it and the data was read back after a restart.
- The canvas, the storage and the agent layer get a second reader whose only job is to break them.
- A number in a document comes from a run on this code. Everything else is marked as an estimate.

## When to stop

A part is finished when its tests pass, a reviewer finds nothing serious in two rounds, and what is missing is written in [limitations](limitations.md). After that, work moves on.

## If time runs short

Foundation, then notes and tasks, then the canvas, then the calendar, then typed canvas operations, then Vouy, then the rest.
