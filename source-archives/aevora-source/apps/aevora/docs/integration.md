# Agents and Vouy

Agents can read and change the workspace through a fixed set of typed operations. The app works fully without any of this, and it is off until a person turns it on. The code is in `crates/bridge`.

## How it fits together

```text
Vouy or another MCP host
   │ starts, talks over standard input and output
   ▼
aevora mcp --workspace … --grant …
   │ the app is open                    │ the app is closed
   ▼                                    ▼
local endpoint of the app        opens the workspace itself
   └───────────────┬───────────────────┘
                   ▼
              api::call          the one place that decides
                   ▼
        core_model::Workspace    the same checks as for a person
```

Vouy already speaks the Model Context Protocol and has a list of servers, so Aevora is one of those servers. Nothing in Vouy was changed, and Aevora brings no agent and no language model of its own. Any other MCP host works the same way.

## Connecting

In the app: Agents, Connect a program. Or in a terminal:

```sh
aevora agents add Vouy --level edit --tasks edit --notes view --connect vouy
aevora agents list
aevora agents revoke Vouy
aevora status
```

`--connect vouy` runs `vouy mcp add --global aevora -- …`, the command that Vouy has for this, and then asks Vouy to start the server once. Without it, the command prints the entry that other hosts take in their settings file.

What can go wrong and what happens then:

| Situation | What happens |
| --- | --- |
| Vouy is not installed | Settings say so and offer the entry for other hosts. Nothing else changes. |
| Vouy is too old to manage servers | The app says which version was found |
| Vouy hangs, fails or answers with something else | The command is stopped after 20 seconds. The settings say that Vouy could not be asked and offer to look again. |
| Aevora is closed | The agent works on the files directly, under the same rules. Removing objects needs a person, so that is refused with a reason. |
| The app is open with agents turned off | The agent hears why, and nothing is touched |

"Connect" in the settings makes the grant first, runs the same command as the terminal, and takes the grant back when Vouy does not accept it. Connecting again keeps the grant and its name. "Disconnect" ends the access at once and then removes the entry from Vouy. When the app is closed or shows another workspace while Vouy connects, the access stays in the list, and the next "Connect" replaces it.

When Vouy is connected, the settings also offer a guide: a short text that teaches it to make tidy canvases. It is saved as the skill `aevora-guide` in `~/.vouy/skills`, only when a person asks for it, and removed with "Disconnect". A skill with this name that Aevora did not put there is never touched.

`aevora agents add` can turn agents on while the app is open. The app reads that switch again when its window gets the focus.

## What an agent may do

A person gives each agent a **grant**:

| Part | Choices |
| --- | --- |
| Canvases | All, or only chosen ones and those the agent makes |
| On those | View, or edit |
| Removing objects | Ask each time, or allowed. Taking away a connector or the frame of a group (`disconnect`, `ungroup`) is a change that can be taken back, and nobody is asked. |
| Tasks, projects, events | None, view, edit. Projects and events are never changed by agents. |
| Notes and documents | None, view, edit |

- A grant belongs to one workspace. Its secret is 256 random bits in a file only you can read, in the settings folder. The workspace holds only its SHA-256. The secret is not in the entry that Vouy keeps.
- Taking access away works at once, also in a session that is running.
- Names of things an agent may not see are left out of what it reads.
- There is no tool that takes a path, reads a file, runs a command or opens an address. Images and attachments cannot be added by agents.
- Agents cannot erase the trash, change settings or change grants.

**What this does not protect against:** an agent host that can run commands as you can also read your files, including the workspace and the secret. The limits hold for everything that goes through Aevora. See [limitations](limitations.md).

## What a person sees

- **Changes** show at once in what is open. When the canvas is not open, one line at the bottom of the window says what happened, such as "Vouy changed 6 things in Roadmap", with "Show" and "Undo". Calls in a row are told together. A page that an agent changed is told also when it is open, because `Ctrl+Z` in a page takes back only what the person did. "Undo" puts the page back unless it changed since. The history of the page keeps the text before and the name of the agent. The last 100 texts that agents replaced are also files in `.aevora/agents/earlier/`.
- **Questions**, such as before objects are removed, come up as a card over everything, with the names of what goes. The keyboard starts on "Refuse", and a card that has just appeared takes no answer until keys and mouse rest for a moment, so that a key or click meant for something else does not allow anything. The click that brings the window to the front does not count either, and shortcuts wait behind the card. "Look first" shows the objects on their canvas and keeps the question. Several questions wait in a row. A question does not appear until the person has not typed for two seconds. After three refusals within a minute, the next questions of that agent wait as one line at the top of the window. Names stand in quotes on one line and are cut when they are long, so that a name cannot pass for a part of the question.
- **No answer within eight minutes** is a refusal, and the agent hears why. When the agent gives up first, loses its access, or the canvas is deleted, the card goes away.
- When the window is in the background or minimized, it still answers. A question then asks for attention and sends a notification of the system, if those are on, but not more than one in 30 seconds.
- **Agents** in the rail lists what agents did, in runs: steps of one agent that are less than ten minutes apart. "Undo" takes back a run, as far as its steps can still be undone, and says when some could not. What a person changed since stays. Each agent has a page with what it may do.
- What the person is typing in or dragging is `busy` for agents until it is done. A page counts only while the window has the focus and until five seconds after the last key.

## The connection to the open app

Only one process may have a workspace open, so `aevora mcp` hands calls to the app when it runs. The app listens on a Unix socket in the private folder `.aevora/agents` (mode 0600). When that path is too long for a socket, it is in a private folder of its own among the temporary files. Where there are no such sockets, the app listens on a loopback port. The address and a new key are in `.aevora/endpoint.json`, also readable only by you.

A process is not trusted for being on this computer. Both sides prove with fresh random values that they know the key, before the secret of the grant is sent. The key is new each time the app starts. Greetings are at most 4 KiB, calls 4 MiB with at most 200,000 values, there are at most 8 connections at once and 5 of one agent, and a caller has 10 seconds to say what it wants.

## Versions

- MCP: `2025-11-25`, `2025-06-18` and `2025-03-26`. Another version is answered with the newest of these, as the protocol asks.
- The API is version 1. `get_status` returns `{"api": {"version": 1, "oldest": 1}}` and the tools that this grant can use. A call can carry `api_version`, and one that is not supported is refused with the range that is.
- The app and the command compare versions before they talk. If one of them is too old, the agent hears which.

## Tools

| Tool | What it does |
| --- | --- |
| `get_status` | The name of the workspace, capabilities, access, limits, the canvas on the screen. Works without access, and then only says that there is none. |
| `list_canvases` | Id, title, counts and revision |
| `get_canvas` | Objects and connectors as JSON, an outline, or SVG. Can be limited to a region, to types, to what is visible or selected. In pages. |
| `search_workspace` | Everything the grant may see, also objects on canvases |
| `create_canvas` | With a first set of operations if wanted |
| `apply_canvas_changes` | Up to 500 operations as one step: all or nothing |
| `delete_canvas_objects` | Asks a person first, unless the grant allows it |
| `undo_canvas_changes` | Takes back own steps, never those of others |
| `get_items` | Tasks, notes, documents, events, projects |
| `save_items` | Creates or changes tasks and pages, or makes tasks from objects and links them. A task can have a planned day and hour, a length, a last day, a state, "this evening" and "someday". |

All definitions together stay under 8 KiB and there are ten, because Vouy shows a server's tools at once only within those limits.

The operations of `apply_canvas_changes` are `add`, `update`, `move`, `connect`, `update_connector`, `disconnect`, `group`, `ungroup`, `mind_map`, `add_topic`, `set_parent`, `fold`, `arrange` and `describe`. An operation can use `$name` for something an earlier one in the same call made:

```json
{
  "canvas": "c_…",
  "label": "Sketch the release",
  "request_id": "sketch-1",
  "ops": [
    {"op": "add", "type": "card", "id": "$plan", "title": "Plan"},
    {"op": "add", "type": "sticky", "id": "$risk", "text": "No Windows machine", "near": "$plan"},
    {"op": "connect", "from": "$plan", "to": "$risk", "label": "watch"}
  ]
}
```

The answer maps the names to ids that never change, and gives the new revisions and the step (`tx`) that `undo_canvas_changes` takes.

Limits keep one agent from holding up the window: a batch stops after 3 seconds and changes nothing (`too_large`), `arrange` takes at most 5,000 objects, a map has at most 200 levels, and an answer is about 12 KiB (a picture up to 256 KiB), with a flag where something was cut. One very large operation can still take a moment.

## When a person works on the same canvas

- Every object has a revision. Changing words needs the revision the agent read. If a person changed the object since, the call fails with `conflict` and the current state, and nothing of the call is applied.
- What a person is typing or dragging right now is answered with `busy`, also when a call would only fold the branch it is in.
- What an agent adds goes to free space when it gives no place. A map that a person arranged by hand is not laid out again.
- Changed objects are marked on the canvas with the agent's name until a person looked at them. The person can keep them or take the step back, also later. Taking back leaves alone what was changed since.
- A canvas remembers the last 200 agent steps, or fewer when they were large (10,000 changed objects together).

## Errors

A failed call changes nothing. The answer has `isError` and an object with `code`, `message`, and for a batch the index of the operation.

`invalid` `not_found` `conflict` `busy` `forbidden` `approval_required` `declined` `unauthorized` `unsupported_version` `unavailable` `too_large`

A call with a `request_id` can be sent again after a lost answer. The work is done once, and the first answer comes back.

## Records

`.aevora/agents/activity.jsonl` holds the last thousand things agents did or tried, with the time, the agent and one plain sentence. The app shows it under Agents. It stays on this computer.

When an agent replaces the text of a page, the text before is a version in the history of that page. The last 100 of them are also kept in `.aevora/agents/earlier`.
