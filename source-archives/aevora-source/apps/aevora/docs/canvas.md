# The canvas

A canvas is an unbounded plane with typed objects and connectors on it. It is stored as data, never as a picture or as one block of text. The code is in `crates/core/src/canvas`.

## Objects

Every object has an id that never changes and is never used again, a place (`x`, `y`), a size (`w`, `h`), a drawing order (`z`), a tint, an optional group, a lock, links to tasks and pages, a revision, and who changed it last and when.

| Type | Holds |
| --- | --- |
| `card` | A title and Markdown text |
| `sticky` | A short text |
| `text` | Free text in one of four sizes |
| `shape` | Rectangle, rounded, ellipse, diamond or hexagon, with text |
| `image` | The name of a file in `attachments/` |
| `link` | A web address and a title. Only `http`, `https` and `mailto`. |
| `item` | A note, document, task, event, project or canvas of the workspace, shown live |
| `group` | A frame with a title. Moving it moves what belongs to it. |
| `topic` | A topic of a mind map: its text, its parent, its place among its siblings, whether its branch is folded |
| `ink` | A freehand line, stored relative to its box, so it can be resized |

A **connector** joins two ends. An end is either an object, with an optional side, or a fixed point. It has a label, a route (curve, straight, elbow), a dash and a mark at each end. The ends follow the object by id. Nothing has to be updated when an object moves, so connectors cannot come loose.

A mind map is not a separate thing. Topics are objects with a `parent`, so they can be connected, grouped, colored and linked to tasks like anything else. The central topic holds the direction of the map and whether it is laid out by itself. When a person moves a topic by hand, automatic layout goes off for that map, and it stays off until they ask to tidy it.

## Changes

```text
board.edit(by, "Move 3 objects")   collects changes in a draft
    draft.put / update / remove …  nothing is visible yet
draft.commit()                     checks all of it, then applies all of it or nothing
```

The check refuses numbers that are not finite, coordinates and sizes beyond the limits, connectors to objects that do not exist, groups inside themselves, topics that would be their own ancestor, and image names that are paths. A refused draft leaves the canvas as it was and says which object was the reason.

One commit is one step: one line in the journal, one undo, and one entry in the agent history if an agent made it. Typing and nudging join into one step when they follow each other within two seconds.

Undo and redo hold 400 steps for as long as the canvas is open. Agent steps are also kept in a file, the last 200, and can be taken back one by one later. Taking back an old step leaves alone every object that was changed since, or that something newer depends on, and says which.

## What agents changed

An object that an agent added or changed carries a mark with the name of the agent, the step and the time, until a person has looked at it. The marks are part of the file, so they survive a restart.

## Files

`canvas.json` is a snapshot with one object per line, so two versions can be compared with ordinary tools:

```json
{
"format": "aevora-canvas",
"version": 1,
"seq": 42,
"info": {"id": "c_…", "title": "Garden plan", …},
"nodes": [
{"id": "k_…", "x": 0.0, "y": 0.0, "w": 240.0, "h": 132.0, "z": 1.0, "kind": {"type": "card", "title": "Beds", "text": ""}, …}
],
"edges": [
{"id": "l_…", "from": {"node": "k_…", "side": "auto"}, "to": {"node": "k_…", "side": "auto"}, …}
]
}
```

`journal.log` gets one line per step after that snapshot: a checksum, a space, and what the changed objects look like now. `seq` counts steps. A line that is older than the snapshot is skipped, so a crash between writing the snapshot and clearing the journal repeats nothing.

Opening a canvas reads the snapshot, applies the journal up to the first damaged line, drops links to things that do not exist, and reports what it had to do. See [storage](storage-and-privacy.md) for saving and recovery.

A new version of the format adds a step to `MIGRATIONS` in `shelf.rs`. Files from a newer version are refused, not guessed at.

## Speed

Boxes are kept column by column in `geometry::Rects`. Asking what is visible, what a lasso touches and what to snap to goes through [the Zig library](zig.md) and looks at every box. That takes less than a tenth of a millisecond for the largest canvas that is allowed, 50 000 objects, so there is no tree to keep up to date. Only visible objects are drawn.
