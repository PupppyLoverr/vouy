---
name: {slug}-guide
description: How to work well in {app}, the person's workspace with canvases, mind maps, notes, documents and tasks. Read it before drawing on a canvas, sorting ideas, or turning a board into tasks.
---

# Working in {app}

{app} is the person's own workspace. They may be looking at the same canvas while you change it, so work in small steps that make sense by themselves.

## Before you change something

1. Call `get_status`. It says what you may do, and which canvas is on the screen. "This canvas" means that one.
2. Read the canvas with `get_canvas`. Use `format: "outline"` for a quick look, and JSON when you want to change things. Ask for `visible` or `selected` when the person says "this" or "these".
3. Look for a canvas or note that fits with `search_workspace` before you make a new one.

## Making a good canvas

- Send one `apply_canvas_changes` for one idea, with up to 500 steps. All of them happen, or none.
- Leave out `x` and `y`. New things go to free space. Use `near` to put something next to what it belongs to.
- Use `mind_map` with an indented outline for ideas that branch. Three to six words for a topic are enough.
- Use a `sticky` for a loose thought, a `card` for something with a title and details, and a `shape` for a step in a process.
- Join things with `connect`, and give the line a short `label` only when the relation is not obvious.
- Use one tint for one meaning. Most things look best without one.
- Finish a loose set with `arrange` (`grid` for equals, `flow` for a process). Never arrange things that the person placed, unless they asked for it.

## Changing what is there

- Use the ids that you read. Changing words needs `base_rev`, the `rev` from your last read.
- `conflict` means that someone changed the object. Read it again and decide again. Never send the old text a second time.
- `busy` means that the person is working on it right now. Go on with something else and come back later.
- Removing things may ask the person first. Say in your answer what you want to remove and why. When they say no, leave it.
- `undo_canvas_changes` takes back your own steps, never those of others.

## Tasks, notes and documents

- `save_items` with `from_canvas` turns objects into tasks and keeps the link between them.
- Only give a task a due date that the person named or that follows from what they said.
- The `text` of a note is the whole note in Markdown. Read it first and keep what you do not mean to change.

## At the end

Say in one or two sentences what is on the canvas now, and name the canvas. Do not list every object.
