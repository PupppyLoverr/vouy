# Architecture

```mermaid
flowchart TB
    subgraph program["aevora, one program"]
        desktop["desktop<br/>window, views, controls"]
        bridge["bridge<br/>agent operations, grants, MCP server"]
        core["core-model<br/>files, pages, tasks, calendar, canvas, search"]
        geometry["geometry<br/>Rust around a Zig library"]
        desktop --> core
        desktop --> bridge
        bridge --> core
        core --> geometry
        desktop --> geometry
    end
    core <--> files[("Workspace folder<br/>Markdown and JSON")]
    agent["Vouy or another MCP client"] <-->|"stdin and stdout"| bridge
```

Arrows point at what a part knows about. The model knows nothing about windows or agents, and the window knows nothing about files.

## One program, two ways to start

- `aevora` opens the window.
- `aevora mcp` serves one agent over standard input and output, without a window. If the window is open on the same workspace, requests go to it, so there is one owner of the data at any time. If not, the command opens the workspace itself for as long as it needs.

## The model

`Workspace` owns everything that is open: the lists of tasks, projects and events, the index of pages, the canvases and the trash. Views and agents change things only through it:

- `put`, `change` and `remove` for tasks, projects and events. Each call has a label ("Complete task") and becomes one step in the undo history. Putting something back from the trash is a step too. `undo` passes over the steps of agents, and it says once what cannot be taken back, such as emptying the trash.
- `pages` for Markdown files. The body of a page is read when it is opened.
- `boards` for canvases. `Board::edit(by, label)` collects operations, checks them, and applies all or none. The step goes to the journal, to the undo history of that canvas and, if an agent made it, to the agent history.

`Workspace::generation()` counts changes. A view that shows something costly remembers the number and works again only when it differs.

`Ref` points at any kind of thing by kind and id. Ids are random and never reused, so a link to something deleted is known to be broken instead of pointing at something else.

## Threads

| Thread | Does |
| --- | --- |
| Main | Window, input, drawing, every change to the model |
| Writer | All writes to disk, in order. The main thread gets back what was saved and what failed. |
| Short-lived ones | File dialogs, reading pictures, looking for changes on disk, serving agents |

The model is not shared between threads, so there are no locks around it. Other threads send messages and wake the window.

## A frame

1. `tick` takes in finished work: saves, scans, pictures, agent requests, reminders. It says when it wants to be called again.
2. The rail, the sidebar, the tabs, the view and the details draw, then sheets, menus and messages.
3. Commands from shortcuts, menus, the palette and views were put into one queue meanwhile. They run now, so that no view goes away while it is being drawn.

When nothing changes, no frame is drawn and the program uses no processor time.

## What is where

| To change | Look at |
| --- | --- |
| A command or shortcut | `desktop/src/commands.rs`, `shell.rs` (`Cmd`) |
| Colors, type, spacing | `desktop/src/theme.rs`, `kit/` and [the design system](design-system.md) |
| A page of the app | `desktop/src/views/` |
| Tabs, rail, sidebar, the timer | `desktop/src/tabs.rs`, `rail.rs`, `sidebar.rs`, `timer.rs` |
| Earlier versions of pages | `core/src/history.rs` |
| How something is saved | `core/src/store.rs`, `pages.rs`, `canvas/shelf.rs` and [storage](storage-and-privacy.md) |
| What a canvas can hold | `core/src/canvas/model.rs` and [the canvas](canvas.md) |
| What an agent can do | `bridge/src/` and [the integration](integration.md) |
