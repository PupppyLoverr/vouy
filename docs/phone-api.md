# The phone API

How the Vouy phone app talks to a Vouy server. `docs/mobile-app-plan.md` explains the app around it.

The phone pairs once with a `vouy://` link, opens a WebSocket to the server and says `{"do": "hub", "key": ..., "v": 1}`. After that every request is one JSON object with an `id` and an `op`, and every answer carries the same `id` with either `ok` or `error`. An `error` is a plain sentence that can be shown to a person as it is.

The server also sends lines nobody asked for: `{"list": row}` when a task changes, `{"news": "<area>"}` when something in an area changed and should be read again, and `{"run": ...}` lines for tasks the phone has open. These reach every phone of the same person, so a change made on one phone shows on the others without asking. A `news` line may carry more fields (such as `folder`); a phone that only reads `news` still works.

Task rows carry `session`, `title`, `cwd`, `project`, `state` (`working`, `waiting`, `failed` or `idle`), `started`, `doing` (a few words such as "Editing card.rs", only while it works), `question` (it waits for an answer, not a permission), `from` (`tide`, `crew`, `flock` or null), `pinned`, `archived`, `files`, `added`, `removed` and `why`. A `list` line may leave out the last ones; the phone keeps what it knew.

Run every live check with `VOUY_ENGINE=/path/to/vouy server/smoke_phone.sh`, or name the ones you want: `server/smoke_phone.sh files git`.

Areas:

- [hub: tasks, live](#hub-tasks-live)
- [sessions](#sessions)
- [files](#files)
- [git](#git)
- [sites](#sites)
- [sims](#sims)
- [screen: look at the server's screen in a call](#screen-look-at-the-servers-screen-in-a-call)
- [studio](#studio)
- [crew: the teammates](#crew-the-teammates)
- [flock: several models on one goal](#flock-several-models-on-one-goal)
- [tides: tasks that run on a schedule](#tides-tasks-that-run-on-a-schedule)
- [knows: what Vouy knows and uses](#knows-what-vouy-knows-and-uses)
- [accounts: AI accounts, models and the default](#accounts-ai-accounts-models-and-the-default)
- [prefs: how Vouy works](#prefs-how-vouy-works)
- [usage: tokens and cost](#usage-tokens-and-cost)
- [imports: bring chats from other coding tools](#imports-bring-chats-from-other-coding-tools)
- [team: your organization and yourself](#team-your-organization-and-yourself)
- [texts: send Vouy a task from another app](#texts-send-vouy-a-task-from-another-app)
- [push: notifications on the phone](#push-notifications-on-the-phone)
- [machine: this server (live)](#machine-this-server-live)

## hub: tasks, live

The ops without a dot belong to the hub itself (`server/src/hub.rs`).

| op | request | answer |
|---|---|---|
| `list` | `{"cursor":null}` | `{"sessions":[row,...],"next":"<cursor or null>"}`, newest first. Rows: see the top of this file and [sessions](#sessions). |
| `folders` | `{}` | `{"work":"/work","folders":["aurora","site"]}` |
| `new_folder` | `{"name":"aurora"}` | `{"path":"/work/aurora"}` |
| `new` | `{"cwd":"/work/aurora"}` | `{"run","session","cwd","title","reset","state","options","commands","cursor","upto"}`, then the task's lines |
| `open` | `{"session":"a0eX","cwd":"/work/aurora","run":"<last run or null>","after":<last seq>}` | the same as `new`. With the same `run` and `after`, only what the phone missed comes again; `reset:true` means start over. |
| `prompt` | `{"run":"c2b3","key":"<unique>","prompt":[{"type":"text","text":"..."}]}` | `{"steer":false}`. While a turn runs a text joins it (`steer:true`). The same `key` twice gives one answer. |
| `answer` | `{"run","ask":"hub-17","option":"allow_once"}` | `{"gone":false}`; `gone:true` when someone answered first |
| `stop` | `{"run"}` | `{}` |
| `option` | `{"run","config":"model","value":"fake-1"}` | `{}`; then `{"run","options":[...]}` |
| `history` | `{"run","cursor":"..."}` | older parts of the task |
| `rename` | `{"run","title":"Release 0.4.2"}` or `{"session":"a0eX","title":"Release 0.4.2"}` | `{}`. With `session` the task need not be open: the server opens it for a moment. A name must be on one line: "Give the task a name on one line." Then every phone of that person gets the new `{"list": row}`. |
| `leave` | `{"run"}` | `{}`; this phone stops getting the task's lines |

Lines for an open task: `{"run","seq","msg"}` (the engine's updates, in order), `{"run","turn":"start"}`,
`{"run","turn":"end","stopReason":"end_turn"}` or, when the turn failed, `{"run","turn":"end","error":"Invalid request"}`
with the plain reason (the same words as the row's `why`), `{"run","ask","open":true,"msg"}` and `{"run","ask","open":false}`,
`{"run","options":[...]}`, and `{"run","over":true,"error":"..."}` when the engine stopped.

A task whose first turn failed keeps its first words as its `title` (the engine would call it "Untitled session").

## tools: what a phone task can use

When the hub starts the engine for a person's task it offers these tools from the server
(`server/src/phone/tools*.rs`). They have the same names, arguments, words and refusals as the desktop app's.
The engine calls them with `libvouy/tool_call`; the server runs each one as the engine's user, in a short-lived
`vouy-server phone tool.<name>` child, inside the task's folder, with a time limit, and stops it, and anything it started, with the task.

| tool | offered | asks first | what it does on the server |
|---|---|---|---|
| `media_generate` | always | yes, every call | Pictures with the Picture model, speech with the Speech model, `image_search` on Wikimedia. Files go to `<task folder>/.vouy-media/`, at most 8 MB each; a `.vouy-media` that is a link is refused. Video is refused as on the desktop. |
| `document_create` | always | yes | Markdown, HTML, slides, charts and 3D cubes, as on the desktop, only inside the task's folder (no `..`, no links, not in `.git`), at most 4 MB. |
| `team_ask` | while `several` is on | yes | Asks up to 12 of the server's AI accounts at once. `several` is read again when it runs: "Ask several models is off. Turn it on on your phone in Settings, How Vouy works." |
| `memory_manage` | admins only | no | The same store as `knows.memory`. Only words the person typed can be saved. A member gets "Only an admin can change what Vouy remembers on this server." |
| `tides` | unless the admin turned Tides off | `run`, `resume`, `delete`, `remove`, `create` and `set_access` ask; `list` and `pause` don't | The same Tides as [tides](#tides-tasks-that-run-on-a-schedule). |

The desktop does not ask before `media_generate` or `team_ask`; the server does, because both can cost money.
The phone shows the question with its own words: "Make this picture?", "Make this sound?", "Write this document?",
"Ask several models?", "Make this Tide?", "Run this Tide now?", "Delete this Tide?", with the prompt, path or Tide name under it.

Settings and keys are read when a tool runs. Keys come from where the desktop reads them on that computer:
`~/.vouy/keys.json` (only when the account still points at the vendor), else `OPENAI_API_KEY`, `OPENROUTER_API_KEY`,
`XAI_API_KEY`. No key is ever sent to a phone. With no key the tool answers, for example:
"Making pictures with openai/gpt-image-1 needs an OpenAI key. Add one on your phone in Settings, AI accounts.
Or pick another picture model on your phone in Settings, How Vouy works."
Speech "On <server>" uses `espeak-ng` on the server; without it: "Speech on this server needs espeak-ng installed. Or pick
OpenAI as the speech model on your phone in Settings, How Vouy works."

A finished `media_generate` call ends with `{"status":"ok","path":"<task folder>/.vouy-media/<name>.png"}`. The phone
then shows the picture in the chat (tap opens it full screen) or a row that plays the sound; both come through
[`files.picture`](#filespicture), which also serves mp3, wav, m4a and aiff.

Left out because they need the desktop itself: `bg_task` (the background tasks panel), `browser_inspect` and
`browser_screenshot` (browser panes), `computer_use`, `imessage_send`, `email_send`, `voice_call`, `toolkit`
and `crew_delegate` (the phone has [crew](#crew-the-teammates) and [flock](#flock-several-models-on-one-goal)).

For tests only: `VOUY_MEDIA_URL` (an `http://127.0.0.1` or `http://localhost` address) replaces the picture and
speech services, so `server/smoke_phone.sh tools` runs against a local stand-in.

## sessions

Everything about tasks beyond `hub.rs`'s own ops (`list`, `new`, `open`, `prompt`, `answer`, `stop`, `rename`, `history`).
Send `{"id":1,"op":"sessions.<verb>", ...fields}`. Times are unix seconds. `project` is the folder name of `cwd`.
Errors are `{"id":1,"error":"One plain sentence."}`.

### Extra fields on the hub's `list` rows

Each row of `{"op":"list"}` now also has:

```json
{"session":"a0eXomIZQCcF","run":"c2b3...","cwd":"/work/aurora","title":"Release 0.4.2","state":"idle","updated":"2026-12-31T10:20:32Z","ask":null,
 "project":"aurora","pinned":true,"archived":false,
 "started":1798712400,"files":3,"added":42,"removed":7,"why":null}
```

- `started`: when the last turn started. `files`: files the last turn changed. `added`/`removed`: lines the last turn's edits added and removed (from its edit and write calls; `null` when it can't be known). `why`: one line when the last turn failed, else `null`.
- Archived tasks stay in the list with `archived: true`; the phone hides them. Side chats never show.
- In an organization a member sees, opens and changes only the tasks they started from the phone. Tasks started on the computer belong to the owner's key. The hub's `open` refuses another member's task with "This task is not there anymore." The server keeps who started what in `<data>/phone/owners.json`.

### Task menu (XTaskMenu)

| op | request | answer |
|---|---|---|
| `sessions.pin` | `{"session":"a0eX","on":true}` | `{"pinned":true,"count":1}` (also takes `sessions`; `on:false` unpins) |
| `sessions.archive` | `{"session":"a0eX","on":true}` or `{"sessions":["a","b"],"on":false}` (unarchive) | `{"archived":true,"count":1}` |
| `sessions.delete` | `{"sessions":["a0eX"]}` | `{"deleted":1}`. Refuses a task that is working or waiting for you: "Stop this task before you delete it." A task that is open but resting is closed first, so it leaves the list at once. |
| `sessions.fork` | `{"session":"a0eX","turn":2}` (`turn` = keep through the 2nd message you sent; leave out to duplicate the whole task) | `{"session":"Bq9...","cwd":"/work/aurora","title":"Release 0.4.2"}`. Open it with the hub's `open`. |
| `sessions.share` | `{"session":"a0eX"}` | `{"title":"Release 0.4.2","text":"# Release 0.4.2\n\n**You:** ship it\n\n**Vouy:** Done ...","cut":false}` |

Rename uses the hub's `rename` (it works on a task that is not open). After a pin or an archive, every phone of that person gets the changed `{"list": row}` with `pinned` and `archived`. Pins and archives are kept in `~/.vouy/tasks.json` of the engine's home (`{"pinned_threads":[...],"archived_threads":[...],"archived_at":{"id":unix}}`, the desktop's names).

### Archive (XArchive)

`sessions.archived` `{"q":"font"}` (`q` optional) →

```json
{"months":[
  {"label":"This month","month":"2026-12","tasks":[{"session":"s1","title":"Try a darker sidebar","project":"aurora","cwd":"/work/aurora","updated":1798300000}]},
  {"label":"November","month":"2026-11","tasks":[{"session":"s4","title":"Import from the old app","project":"notes","cwd":"/work/notes","updated":1795800000}]}
 ],"cut":false}
```
At most 500 tasks; `cut` says when there were more. The date under each title is `updated`.
Unarchive button: `sessions.archive` with `on:false`. Select and delete: `sessions.delete`.

### Search (XSearch)

`sessions.search` `{"q":"login"}` (2 to 100 characters) →

```json
{"tasks":[{"session":"s1","title":"Fix the login redirect","project":"aurora","cwd":"/work/aurora","updated":1798710000,"state":"idle","archived":false}],
 "messages":[{"session":"s9","title":"Release notes for 0.4.1","project":"aurora","who":"vouy","snippet":"…after login people go back to the page…","at":1798000000}],
 "cut":false}
```
`state` is `working`, `waiting`, `failed` or `idle`. The phone highlights `q` inside the strings itself. `cut` is true when a list hit its limit. The Files part of XSearch is `files.find` (see files.md).

### What you did on a day (`/today`)

`sessions.today` `{"from":1798632000,"to":1798718400}` →

```json
{"tasks":[{"session":"s1","title":"Fix the login redirect","project":"aurora","messages":3,"files":2,"at":1798710000}],"cut":false}
```
Read from your own tasks' logs, so no model is asked. `from` and `to`: where the day starts and ends on the phone, in seconds, so the clocks going forward or back are already counted. At most 26 hours, within the last seven days. `messages`: what you wrote that day. `files`: files changed, each counted once per task. A task with neither is left out. Newest first, at most 200 (`cut`).

### Inbox: Now (XNeeds)

`sessions.needs` `{}` →

```json
{"items":[
  {"kind":"ask","run":"r7","session":"s1","title":"Release 0.4.2","project":"aurora","ask":"1","what":"Wants to run","code":"git push origin main",
   "choices":[{"id":"reject_once","label":"Don't allow","kind":"reject_once"},{"id":"allow_once","label":"Allow","kind":"allow_once"}],"reply":false,"at":1798710000},
  {"kind":"question","run":"r8","session":"s2","title":"Pricing pages","project":"site","ask":"2","what":"Should the new page keep the yearly toggle?","code":null,
   "choices":[{"id":"q0","label":"Keep it","kind":"allow_once"},{"id":"q1","label":"Drop it","kind":"allow_once"}],"reply":true,"at":1798710100},
  {"kind":"failed","run":null,"session":"s3","title":"Rain charts","project":"tides","cwd":"/work/tides","what":"Build failed","why":"Cannot find module d3-scale",
   "fix":{"label":"Install it","prompt":"It stopped because d3-scale is missing. Install d3-scale the way this project installs its packages, then try again."},"at":1798709000}
]}
```
- `fix` on a `failed` item, or null when the server has no reason to show: a missing package, module or command seen in the failure or in the last tool output of that turn gives `Install it`; any other failure gives `{"label":"Try again","prompt":"It stopped with this problem: <why> Try again."}`. One tap sends `prompt` to that task as a new message and dismisses the item; no model is asked to make it.
- Answer `ask`/`question` with the hub's own `{"op":"answer","run":"r7","ask":"1","option":"allow_once"}`. A typed reply (`reply:true`): `option` = `"__text__:" + the words`.
- `failed`: Open = hub `open`; anything else (Install it) = a new `prompt` in that task; `sessions.dismiss` `{"session":"s3"}` → `{}` takes it off the list (only your own tasks; otherwise "That task is not there anymore.").
- `at` of an `ask` or `question` is when you asked for the list, not when the task started waiting.
- Choices come in the engine's order. Kinds: `allow_once`, `allow_always`, `reject_once`, `reject_always`.

### Ideas for a new task (XNewTask)

`sessions.ideas` `{}` →

```json
{"ideas":[
  {"title":"Fix Rain charts","sub":"umbrella, No module named 'pandas'","kind":"failed","project":"umbrella","prompt":"The task \"Rain charts\" stopped with this problem: No module named 'pandas' Find out why and fix it."},
  {"title":"Commit the work in aurora","sub":"aurora, 3 files changed","kind":"changes","project":"aurora","prompt":"Look over the uncommitted changes in aurora (3 files changed) and commit them with a short message."},
  {"title":"Follow up on Look for bugs","sub":"aurora, The login page loses your place after a refresh","kind":"tide","project":"aurora","prompt":"The tide \"Look for bugs\" found this: ... Follow up on it."},
  {"title":"Do the TODO in login.rs","sub":"aurora, keep the place after login","kind":"todo","project":"aurora","prompt":"In src/auth/login.rs in aurora there is a TODO: \"keep the place after login\". Do it."}
]}
```
- At most four, mixed by kind, only from what the server can see without asking a model: a task of yours that failed in the last two days (not dismissed), uncommitted changes in a git project, a tide run of the last day whose answer says something (not "nothing new" and the like), and a TODO or FIXME in a changed file (links are not followed). Empty `ideas` when there is nothing.
- Projects looked at: the ones your tasks ran in, newest first, at most six. Without an organization (one owner) every project in the work folder counts.
- `project` is a folder name in the work folder, or `""` when the idea has none (a tide that runs in the home folder): then the phone leaves the project as it was. Tapping an idea fills the composer with `prompt`.
- Fast: git is given about 200 ms in all and the answer is kept for a minute per person.

### Inbox: History (XHistory)

`sessions.history` `{"what":"allowed","before":1798700000}` (both optional; `what` is `allowed`, `denied`, `answered`, `finished`, `failed` or `stopped`) →

```json
{"items":[
  {"at":1798709520,"session":"s1","title":"Release 0.4.2","project":"aurora","what":"allowed","text":"You allowed","code":"cargo test","by":"Sam's iPhone"},
  {"at":1798708560,"session":"s5","title":"Fix the login redirect","project":"aurora","what":"finished","text":"Finished, 3 files changed","code":null,"seconds":95,"files":3},
  {"at":1798704000,"session":"s6","title":"Morning brief","project":"notes","what":"finished","text":"Finished in 41 seconds","code":null,"seconds":41,"files":0},
  {"at":1798650000,"session":"s7","title":"Tidy the readme","project":"notes","what":"denied","text":"You didn't allow","code":"git push"}
 ],"more":true}
```
Newest first, 100 at a time; `before` = the `at` of the last item for the next page. The server keeps this in `<data>/phone/history.jsonl`. Group by local day on the phone.

### Inbox: Pages (XPages)

`sessions.pages` `{}` →

```json
{"docs":[{"path":"/work/aurora/notes/decided.md","title":"What we decided","project":"aurora","by":"Vouy","at":1798710000},
         {"path":"/work/aurora/release-questions.md","title":"Questions for the release","project":"aurora","by":"You","at":1798400000}],
 "tables":[{"path":"/work/aurora/bugs.csv","title":"Bugs to fix","project":"aurora","by":"Vouy","rows":9,"done":null,"group":"owner","at":1798700000},
           {"path":"/work/aurora/release-steps.csv","title":"Release steps","project":"aurora","by":"Vouy","rows":14,"done":6,"group":null,"at":1798600000}]}
```
Pages are the Markdown notes and CSV/TSV tables tasks wrote inside the work folder (from their saved logs; files elsewhere are left out because `studio.read` opens only work files), plus ones made with `studio.new` from the phone (`by:"You"`). `done` counts rows whose status column says done, yes, x or similar, else `null`. `group` is the header of an owner, who, assignee, team or category column when there is one (show "grouped by owner"), else `null`. Open one with `studio.read`; `+` is `studio.new`.

### Side chat (XSideChat)

| op | request | answer |
|---|---|---|
| `sessions.side` | `{"session":"s1","cwd":"/work/aurora","text":"what does the spring value actually do?","side":"k2..."}` (`side` from the last answer, to go on) | `{"side":"k2...","reply":"It sets how small a card gets while you press it. ..."}` |
| `sessions.side_close` | `{"side":"k2..."}` | `{}` |

It is a separate chat in the task's folder that has read the task's conversation. It runs in the engine's Ask mode for itself only (the saved permission mode of the computer is not touched; if Ask mode can't be set it does not start). It may read files and search; anything that would change something, and any question back to you, is refused for it. It closes after 10 quiet minutes and leaves no task behind. Answers can take up to two minutes.

### Plan, helpers and background programs (XPlan)

`sessions.plan` `{"run":"r7"}` (the task must be open in the hub) →

```json
{"steps":[{"text":"Read the card code","status":"done"},{"text":"Add the spring","status":"doing"},{"text":"Build and check on a small screen","status":"todo"}],
 "helpers":[{"id":"c1","name":"Checks the tests","doing":"Running cargo test","state":"working"},{"id":"c2","name":"Looks for other cards","doing":"Found 3 places","state":"idle"}],
 "programs":[{"pid":4121,"command":"npm run dev","since":1798708920,"ports":[3000],"url":"localhost:3000"}]}
```
- `steps` is the task's latest plan (its last `update_plan` call, also after the task was opened again). `helpers` are its subagents (`state` is `working`, `waiting`, `idle` or `failed`). `programs` are programs the agent started in this task's folder that still run (children of the task's engine whose folder is the task's folder; `command` is the program itself, not the shell around it).
- `sessions.helper_stop` `{"run":"r7","helper":"c1"}` → `{"stopped":true}`.
- `sessions.program_stop` `{"run":"r7","pid":4121}` → `{"stopped":true}`.

## files

Ops the phone sends as `{"id":1,"op":"files.<verb>", ...fields}`. The answer is `{"id":1,"ok":{...}}` or `{"id":1,"error":"One plain sentence."}`.

Paths: every `path` is either absolute or relative to the server's work folder (`"aurora/src/ui"`). Only the work folder and task worktrees (`~/.vouy/worktrees/...`) can be reached; anything else is refused. Answers give back `path` absolute, plus short strings to show.

Times are unix seconds. Sizes are bytes. Lists stop at 500 rows and then say `"cut": true`.

Screens: XProjects, XProject (header), XFiles, XFile, XSearch (files part).

After `files.write`, `files.rename`, `files.mkdir`, the last part of `files.upload`, `git.undo`, `git.undo_back` and `git.undo_redo`, every phone of that person gets
`{"news":"files","folder":"aurora"}` and `{"news":"git","folder":"aurora"}` (`folder`: the project). Many changes in a row
give one of each about every 1.5 seconds, not one per change. `git.commit`, `git.push`, `git.switch`, `git.branch` and the
worktree ops send `{"news":"git","folder":...}` the same way.

### files.projects

Every folder in the work folder. XProjects groups them under the server name (from the hub hello). Task counts and states on XProjects come from the task list (`list`), matched by `cwd`.

Request: `{}`

```json
{"work": "/work", "projects": [
  {"name": "aurora", "path": "/work/aurora", "git": true, "branch": "main", "last": 1767173520},
  {"name": "notes", "path": "/work/notes", "git": false, "branch": null, "last": 1767090000}
], "cut": false}
```

- `last`: the newest of the last commit, checkout or staging and the last change in the folder itself (unix seconds).
- For changed-file counts open one project with `files.project`.
- Sorted by `last`, newest first.

### files.project

The XProject header. Request: `{"path": "aurora"}`

```json
{"name": "aurora", "path": "/work/aurora", "git": true, "branch": "main", "changed": 3, "adds": 28, "dels": 3, "worktrees": 2, "last": 1767173520}
```

`path` may be any folder or file in the project, or a task's `cwd`; the answer is about its project. `worktrees`: how many besides the project folder. XProject's second line is the server name plus `branch`. Its task rows come from the task list (`list`) filtered by `cwd`.

### files.list

Request: `{"path": "aurora/src/ui"}`

```json
{"path": "/work/aurora/src/ui", "project": "aurora", "root": "/work/aurora", "crumbs": ["src", "ui"], "git": true,
 "items": [
  {"name": "icons", "kind": "dir", "size": 0, "count": 24, "changed": false},
  {"name": "motion", "kind": "dir", "size": 0, "count": 3, "changed": false},
  {"name": "button.rs", "kind": "file", "size": 2140, "changed": true},
  {"name": "card.rs", "kind": "file", "size": 612, "changed": true},
  {"name": "empty.png", "kind": "file", "size": 90112, "changed": false},
  {"name": "README.md", "kind": "file", "size": 3070, "changed": false}
 ],
 "cut": false}
```

- `kind`: `dir`, `file` or `link`. Folders first, then by name, ignoring case. `.git` is never listed.
- `count`: items in a folder (for the number on the right).
- `changed`: changed since the last commit (for a folder: something inside it changed).
- Show `"Changed"` when `changed`, else the size for files and `count` for folders.

### files.read

A text file. Request: `{"path": "aurora/src/ui/card.rs"}`

```json
{"path": "/work/aurora/src/ui/card.rs", "name": "card.rs", "where": "aurora/src/ui", "text": "use crate::motion::spring;\n...", "language": "rust", "size": 612, "hash": "9f2c...e1", "changed": [1, 10, 11, 12, 13, 14, 15], "fresh": false, "lines": 20}
```

- `changed`: line numbers (from 1) that differ from the last commit. `fresh: true` means the file is new since the last commit (every line is new).
- `language`: a short lower-case name (`rust`, `typescript`, `markdown`, `css`, `json`, `text`, ...).
- `hash`: send it back with `files.write`.
- Over 1 MB: error `"This file is over 1 MB, too big to open here."`. A file that is not text: error `"This file is not text."` (use `files.picture` for pictures and PDFs).

### files.picture

A picture, a PDF or a sound (mp3, wav, m4a, aiff, as `media_generate` makes them). Request: `{"path": "aurora/src/ui/empty.png"}`

```json
{"path": "/work/aurora/src/ui/empty.png", "name": "empty.png", "type": "image/png", "size": 90112, "limit": 8388608, "data": "iVBORw0KGgo..."}
```

- `data` is base64. Over `limit` (8 MB): error `"This picture is over 8 MB, too big to open here."`.
- Types: png, jpeg, gif, webp, svg, heic, bmp, ico, pdf.

### files.write

Save a text file. Request: `{"path": "aurora/src/ui/card.rs", "text": "...", "hash": "9f2c...e1"}`

- `hash`: the one `files.read` gave. Leave it out or send `""` to make a new file (refused when the file exists).
- When the file changed since it was read: error `"This file changed since you opened it. Open it again to see the new version."`.

```json
{"path": "/work/aurora/src/ui/card.rs", "hash": "a71b...04", "size": 640}
```

### files.rename

Request: `{"path": "aurora/src/ui/card.rs", "name": "cards.rs"}` (a new name in the same folder; a link is renamed itself, not what it points to)

```json
{"path": "/work/aurora/src/ui/cards.rs"}
```

### files.mkdir

The folder button on XFiles. Request: `{"path": "aurora/src/ui", "name": "sheets"}`

```json
{"path": "/work/aurora/src/ui/sheets"}
```

Names: no slashes, not starting with `-`, not `.git`, at most 255 bytes.

### files.find

Search by file name and by text. Respects `.gitignore`. Request: `{"q": "login", "path": "aurora"}` (`path` is optional: without it every project is searched; `text: false` skips the text part)

```json
{"q": "login",
 "names": [
  {"name": "login.rs", "path": "/work/aurora/src/auth/login.rs", "where": "aurora/src/auth", "hit": [0, 5]}
 ],
 "texts": [
  {"name": "login_redirect.rs", "path": "/work/aurora/tests/login_redirect.rs", "where": "aurora/tests", "line": 12, "snippet": "fn after_login_goes_back() {", "hit": [9, 14]}
 ],
 "cut": false}
```

- `hit`: `[start, end]` character positions of the match in `name` or `snippet`, for the blue highlight.
- Links are listed by name but their text is not searched, so nothing outside the projects is read.
- At most 50 names and 100 text lines. `cut: true` when there was more, or the search stopped after 3 seconds.

### files.upload

Pictures and files picked on the phone, sent in parts into a hidden folder of a project: `<project>/.vouy/uploads/`. That folder holds a `.gitignore` with `*`, so git never sees it, and files older than 30 days are deleted from every project's uploads folder whenever an upload finishes. The composer uses it for every file that is not a small text file (text up to 200 KB still goes inside the message); pictures up to 8 MB also still go to the model as pictures. Teammates get the paths with `crew.send` `files`.

First part (no `upload` yet):

```json
{"op":"files.upload","cwd":"/work/aurora","name":"IMG_2041.heic","size":1500000,"at":0,"data":"<base64 of at most 1 MB>"}
```

```json
{"upload":"9f2c4e1a7b3d5f60a1b2c3d4e5f60718","got":1048576,"size":1500000,"done":false,"path":null}
```

Next parts send `upload` and `at` = the `got` they were given; the last answer is

```json
{"upload":"9f2c4e1a7b3d5f60a1b2c3d4e5f60718","got":1500000,"size":1500000,"done":true,"path":"/work/aurora/.vouy/uploads/IMG_2041.heic","name":"IMG_2041.heic"}
```

- `cwd`: any folder in a project (or a task's `cwd`); the file goes to that project's uploads folder. The work folder itself is refused with "Pick a project first."
- `got` is how much the server has. If `at` is not `got` (a part was lost), nothing is written and the answer says `got` again, so the phone sends from there. Progress is `got / size`.
- At most 64 MB a file: a bigger `size` is refused at once with "This file is over 64 MB, too big to send from the phone." Parts of at most 1 MB (the phone sends 512 KB).
- The name keeps only its last part; a name already there becomes `IMG_2041 2.heic`.
- In an organization, an upload can only be finished by the person who began it. Unfinished uploads are deleted after a day.
- The same part sent twice at once is written once. Two files with the same name never cover each other.
- If the project's `.vouy` or `uploads` folder is a link that points outside the project, nothing is written and the answer is "Only folders in your projects can take files." A part over 1 MB is refused before it is read: "Send the file in parts of at most 1 MB."

## git

Ops the phone sends as `{"id":1,"op":"git.<verb>", ...fields}`. The answer is `{"id":1,"ok":{...}}` or `{"id":1,"error":"One plain sentence."}`.

`path` is a project, a task's folder (its `cwd`) or a worktree: absolute, or relative to the work folder (`"aurora"`). Times are unix seconds. Lists stop at 500 rows and then say `"cut": true`.

Screens: XChanges, XCommit, XUndo, XWorktrees, XProject (branch line), XTablet (right side: the same as XChanges).

### git.changes

What changed since the last commit, in a project or task folder. Request: `{"path": "aurora"}`

```json
{"path": "/work/aurora", "git": true, "branch": "fix-login", "adds": 28, "dels": 3, "unpushed": 2, "remote": true,
 "files": [
  {"file": "src/auth/login.rs", "name": "login.rs", "dir": "src/auth", "adds": 3, "dels": 1, "kind": "changed"},
  {"file": "src/auth/mod.rs", "name": "mod.rs", "dir": "src/auth", "adds": 1, "dels": 0, "kind": "changed"},
  {"file": "tests/login_redirect.rs", "name": "login_redirect.rs", "dir": "tests", "adds": 24, "dels": 2, "kind": "changed"}
 ],
 "cut": false}
```

- `kind`: `added`, `changed`, `deleted`, `renamed` (then `old` holds the old path), `binary` files have `adds` and `dels` 0.
- `file` is relative to `path`; send it back as `file` in `git.diff` and in `git.commit`'s `files`.
- `unpushed`: commits on this branch the remote does not have (null when the branch has no remote branch yet). `remote`: the project has a remote, so Push and Open PR can work.
- Outside git: `{"path": "...", "git": false, "files": [], "adds": 0, "dels": 0}`.
- A project with no commit yet: every file is `added`.

### git.diff

The rows of one file. Request: `{"path": "aurora", "file": "src/auth/login.rs"}`

```json
{"file": "src/auth/login.rs", "rows": [
  {"kind": "same", "old": 41, "new": 41, "text": "fn after_login(req: &Req) {"},
  {"kind": "del", "old": 42, "new": 0, "text": "    let to = \"/\";"},
  {"kind": "add", "old": 0, "new": 42, "text": "    let to = req.next()"},
  {"kind": "add", "old": 0, "new": 43, "text": "        .filter(|p| is_local(p))"},
  {"kind": "add", "old": 0, "new": 44, "text": "        .unwrap_or(\"/\");"},
  {"kind": "same", "old": 43, "new": 45, "text": "    redirect(to)"},
  {"kind": "same", "old": 44, "new": 46, "text": "}"},
  {"kind": "gap", "old": 45, "new": 47, "text": "12 lines"}
 ], "cut": false}
```

- Three lines of context around each change. `gap` rows stand for lines left out; `text` says how many.
- `old`/`new` are 0 where a side has no line. Show `old` on `del` rows and `new` on the others.
- A new file is all `add` rows. A new link is one `add` row with where it points (never what is there). A file that is not text: `{"file": "...", "rows": [], "binary": true}`. At most 2000 rows.

### git.message

A suggested commit message for XCommit (and "Write it again"). It asks the model the server uses for a short answer, the same way the desktop does; when the model can't answer it builds one from the changes. Takes a few seconds. Request: `{"path": "aurora", "files": ["src/auth/login.rs", "src/auth/mod.rs", "tests/login_redirect.rs"]}` (`files` optional, default all)

```json
{"title": "Send people back to their page after login", "body": "Links to other sites are ignored.\nAdds two tests.", "by": "model"}
```

- `by`: `model` or `changes`.

### git.commit

Request: `{"path": "aurora", "title": "Send people back to their page after login", "body": "Links to other sites are ignored.\nAdds two tests.", "files": ["src/auth/login.rs", "src/auth/mod.rs", "tests/login_redirect.rs"]}`

- `files` optional: without it everything changed is committed. `body` optional.

```json
{"commit": "3f9a2c1", "title": "Send people back to their page after login", "branch": "fix-login", "files": 3}
```

"Commit and push" on XCommit sends `git.commit`, then `git.push`, then `git.pr` when the Open PR switch is on. With nothing to commit, Open PR on XChanges (and More, Open a pull request) shows a sheet with a title made from the branch name and sends only `git.pr`.

### git.push

Request: `{"path": "aurora"}`. Sets the remote branch the first time.

```json
{"branch": "fix-login", "remote": "origin", "pushed": 2}
```

### git.pr

Opens a pull request for the current branch. Uses the GitHub CLI when it is installed and signed in on the server, else a GitHub token in the server's environment (`GH_TOKEN` or `GITHUB_TOKEN`; the desktop keeps no GitHub token that can open pull requests). Pushes first when needed. The token is never sent to the phone. Request: `{"path": "aurora", "title": "Send people back to their page after login", "body": "Links to other sites are ignored.\nAdds two tests.", "base": "main"}` (`base` optional: the default branch; `title` optional: the last commit's first line)

```json
{"url": "https://github.com/sam/aurora/pull/42", "number": 42, "by": "gh"}
```

`existing: true` when the branch already had one (its address comes back). A remote that is not on GitHub: error `"Pull requests can be opened here only for projects on GitHub."`. When neither the CLI nor a token is there: error `"To open pull requests, sign in to the GitHub CLI on the server with gh auth login, or set GH_TOKEN."`.

### git.branches

The Branch row on XCommit. Request: `{"path": "aurora"}`

```json
{"current": "fix-login", "branches": [
  {"name": "fix-login", "current": true, "upstream": "origin/fix-login", "ahead": 2, "behind": 0, "last": 1767173100},
  {"name": "main", "current": false, "upstream": "origin/main", "ahead": 0, "behind": 0, "last": 1767090000}
 ], "cut": false}
```

Newest first.

### git.switch

Request: `{"path": "aurora", "name": "main"}` → `{"current": "main"}`. Git refuses when changed files would be lost; the error says so.

### git.branch

A new branch from here, and switch to it (changes come along). Request: `{"path": "aurora", "name": "fix-login"}` → `{"current": "fix-login"}`.

### git.worktrees

XWorktrees. Request: `{"path": "aurora"}`

```json
{"project": "aurora", "main": {"branch": "main", "path": "/work/aurora", "changed": 0},
 "worktrees": [
  {"name": "fix-login", "branch": "vouy/fix-login-k3x9q2", "path": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/k3x9q2", "cwd": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/k3x9q2", "base": "main", "ahead": 2, "changed": 0, "own": true, "last": 1767173100},
  {"name": "card-spring", "branch": "vouy/card-spring-p0d8s1", "path": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/p0d8s1", "cwd": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/p0d8s1", "base": "main", "ahead": 0, "changed": 1, "own": true, "last": 1767173400}
 ], "cut": false}
```

- `name`: the branch without `vouy/` and its id, to show. `ahead`: commits to merge ("2 commits to merge"). `changed`: files not committed yet ("1 file changed"). Both 0: nothing to merge. Newest first.
- Whether a task is still running there: match a task's `cwd` from the task list against `path` (the task row has `state`). "Open the task" opens that task. "Changes" is `git.changes` with this `path`.
- `own`: made by Vouy, so Merge and Remove are offered.
- `main.branch` is `""` when the project folder is on a commit and not on a branch.

### git.worktree_add

The + button: a new worktree to start a task in. Request: `{"path": "aurora", "title": "Card spring"}`

```json
{"path": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/p0d8s1", "cwd": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/p0d8s1", "branch": "vouy/card-spring-p0d8s1", "base": "main"}
```

Start the task with `new` and `cwd` from here.

### git.worktree_merge

"Merge into main". Commits what is left in the worktree, then merges it into its base branch in the project folder. Request: `{"path": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/k3x9q2", "title": "Fix the login redirect"}` (`title`: the commit message for files not committed yet, usually the task title)

One of:

```json
{"merged": 2}
{"nothing": true}
{"conflicts": ["src/auth/login.rs"]}
{"overlap": ["src/auth/mod.rs"]}
```

- `conflicts`: the two sides change the same lines; the project folder is left as it was. Ask the task to merge `main` into its branch first.
- `overlap`: files changed but not committed in the project folder that the merge would replace. Commit them first.

### git.worktree_remove

Request: `{"path": "/home/vouy/.vouy/worktrees/aurora-1a2b3c4d/k3x9q2"}`. When something would be lost it answers `confirm` and removes nothing; ask, then send again with `"sure": {...the confirm object...}`.

```json
{"confirm": {"dirty": ["src/ui/card.rs"], "unmerged": 2, "stray": 0}}
{"removed": true, "branch_gone": true}
```

### git.undo

XUndo: the checkpoints of a task, the same ones the desktop keeps (`~/.vouy/checkpoints`). Request: `{"session": "sess_7f3a"}`

```json
{"now": {"files": 3},
 "turns": [
  {"ord": 2, "title": "Do the cards too", "at": 1767173880, "files": ["card.rs"], "count": 1, "undone": false},
  {"ord": 1, "title": "Save button", "at": 1767172800, "files": ["button.rs", "save.rs"], "count": 2, "undone": false}
 ],
 "start": {"files": 0},
 "keep_days": 7}
```

- Newest first. `files`: up to 5 names, `count`: all of them. A turn that could not be saved has `"why": "This folder has too many files to save for Undo."` and no Go back.
- `now.files`: files changed in this task that are not undone. `undone: true` turns show "Bring back".
- `keep_days`: how long undone changes can be brought back.

### git.undo_back

"Go back" on a turn: undo that turn and every later one, newest first, so the files are as they were before it. Send the `ord` of the turn the button is on. "Undo every change": `"ord": -1`. Request: `{"session": "sess_7f3a", "ord": 2}`

Optional `"mode"`: `ask` (default), `keep` (leave files changed since by someone else as they are), `replace` (replace them too; they can be brought back).

One of:

```json
{"done": true, "turns": 1, "files": 1, "failed": [], "kept": 0}
{"ask": {"changed": ["src/ui/card.rs"], "shared": []}}
```

- `ask`: nothing was changed. `changed` were edited after the task; `shared` may belong to another task in the same folder. Ask, then send again with `keep` or `replace`.
- Error `"A task is working in this folder. Try again when it finishes."` while a turn of any task runs in that folder. Error `"Someone else is working on this task."` when another member has the task open (also from `git.undo`).

### git.undo_redo

"Bring back". Request: `{"session": "sess_7f3a"}` (all undone turns) or with `"ord": 2` (that turn and the undone ones before it).

```json
{"done": true, "turns": 1, "files": 1, "failed": [], "kept": 0}
```

### Turns

The server takes a checkpoint before each turn a phone starts and saves what the turn changed when it ends, in the same place and format as the desktop, so phone and desktop show the same Undo list. Files undone or brought back are told to the model at the start of the next turn (not with an engine command such as `/compact`, which must stay alone; they are told with the next normal message). `ord` of a phone turn counts the task's saved turns, so the desktop places it by its text.

## sites

Programs listening on the server that belong to a project, and a way for the phone's web view to load them as they are (XBrowser).

### List

`sites.list` `{}` →

```json
{"sites":[{"port":3000,"url":"localhost:3000","project":"aurora","cwd":"/work/aurora","title":"Aurora","command":"npm run dev","pid":4121,"since":1798708920}],
 "proxy":{"user":"vouy"}}
```
- Only programs whose folder is inside the work folder are listed. `title` is the page's `<title>` when it answers within a second, else `null`.
- Errors in the page's console come from the phone's own web view; the server has no page open to read them from.

### Loading a site

The server answers `CONNECT localhost:<port> HTTP/1.1` on its own address and port (the one the app already uses, over the same TLS).

- The app opens the same port on the phone (`127.0.0.1` and `::1` only) and carries each connection through its own `CONNECT`, with user `vouy` and the app's key (or a member's `vs1.` token) as password. The web view then loads `http://localhost:3000/`, so pages, sockets and live reload work unchanged and the page never sees the key. A web view can't do this with a proxy setting: WebKit skips proxies for `localhost`.
- The port is open only while the browser is on screen and the app is in front.
- Pages from anywhere else can't load or call `localhost` from inside the app's browser.
- Without a password the answer is `407` with `Proxy-Authenticate: Basic realm="Vouy"`.
- Only `localhost`, `127.0.0.1` and `[::1]` are reached, and only on a port `sites.list` shows (never the server's own port). Anything else gets `403` and the reason in one sentence.
- A member of an organization needs both "phone app" and "browser preview" turned on.

## sims

iPhone simulators (on a Mac with Xcode) and Android emulators (wherever the Android SDK is) on the server (XSim).
Send `{"id":1,"op":"sims.<verb>","sim":"ios:6F1C...", ...}`. `sim` names a simulator by the `id` each row of `sims.list` gives it (the request `id` stays the request number).

### List

`sims.list` `{}` →

```json
{"machine":"Office Mac mini","sims":[
  {"id":"ios:6F1C...","kind":"ios","name":"iPhone 17","os":"iOS 26.0","on":true,"project":"umbrella","cwd":"/work/umbrella"},
  {"id":"android:emulator-5554","kind":"android","name":"Pixel 8","os":"Android","on":true,"project":null,"cwd":null},
  {"id":"avd:Pixel_9","kind":"android","name":"Pixel 9","os":"Android","on":false,"project":null,"cwd":null}],
 "note":null}
```
`project` and `cwd`: the project this person opened the simulator from, or null. The server can't see which project an app on a simulator was built from, so it only knows what the phone told it: send `"cwd"` (any folder in a project) with `sims.start`, `sims.watch` or `sims.open` and the row keeps that project until the server restarts. Each person has their own. A folder outside the work folder is refused with "Only folders in your projects can be used." A folder that is not there anymore (a deleted project) is ignored, so the op still works. A `cwd` without a leading slash is read inside the work folder. When `project` is null the phone shows the simulator's name instead.
`note` says plainly what is missing, for example on Linux: "iPhone simulators need a Mac with Xcode. Android emulators need the Android tools on this computer." The list is then empty or Android only.

### Use one

| op | request | answer |
|---|---|---|
| `sims.start` | `{"sim":"ios:6F1C..."}` | `{"on":true}` (waits until it has started, up to two minutes). Starting an `avd:` emulator answers `{"on":true,"id":"android:emulator-5554"}`: use that id from then on. |
| `sims.stop` | `{"sim":"ios:6F1C..."}` | `{"on":false}` |
| `sims.shot` | `{"sim":"ios:6F1C..."}` | `{"image":"<base64>","mime":"image/jpeg","width":786,"height":1704}` |
| `sims.watch` | `{"sim":"ios:6F1C...","seconds":30}` | `{"watching":30}`; then `{"news":"sims","sim":"ios:6F1C...","at":1798710000}` arrives about twice a second, for up to 60 seconds, each time the server has a new picture. Fetch it with `sims.shot`, which answers from that picture at once. The news itself carries no picture. Ask again to go on; `seconds:0` stops. |
| `sims.tap` | `{"sim":"ios:6F1C...","x":0.5,"y":0.82}` (0 to 1 across the screen picture) | `{}` |
| `sims.swipe` | `{"sim":"ios:6F1C...","x":0.5,"y":0.8,"x2":0.5,"y2":0.2}` (from x,y to x2,y2, 0 to 1 like a tap) | `{}` |
| `sims.rotate` | `{"sim":"android:emulator-5554","turn":"left"}` (`up`, `left`, `right` or `down`) | `{"turn":"left"}`. Android only: iPhone simulators answer "iPhone simulators can only be turned in the Simulator app on the Mac." The phone turns its frame only when this works. |
| `sims.type` | `{"sim":"ios:6F1C...","text":"hello"}` | `{}` |
| `sims.home` | `{"sim":"ios:6F1C..."}` | `{}` |
| `sims.open` | `{"sim":"ios:6F1C...","url":"http://localhost:3000"}` | `{}` |

On iPhone simulators, tap, swipe, type and the home button need `idb` (fb-idb) installed on the Mac; without it the answer says so. Android uses `adb`.

Ids: `ios:<udid>` for iPhone simulators, `android:<serial>` for a running Android emulator or device, `avd:<name>` for an Android emulator that is not running yet (it can only be started). Android pictures come as `image/png`.

## screen: look at the server's screen in a call

During a voice call with Vouy the phone shows the screen of the computer that runs the server, live, and can let the agent click and type on it (XControl). Send `{"id":1,"op":"screen.<verb>", ...}`.

Only the owner (the paired key) or an admin of the organization may use it; anyone else gets "Only the owner can look at this computer's screen." When the switch "Use the mouse and keyboard" (Settings, How Vouy works; `prefs` key `computer`) is off, every op except stopping answers "Using the mouse and keyboard is off on this server. Turn it on in Settings, How Vouy works, Use the mouse and keyboard."

| op | request | answer |
|---|---|---|
| `screen.watch` | `{"seconds":30}` (at most 60) | `{"watching":30,"machine":"Office Mac mini","click":false}`. The server takes a picture about once a second and keeps the last one. `{"news":"screen"}` arrives only when the picture changed; fetch it with `screen.shot`. When a picture can't be taken the news carries `"error"` with the reason and the watch ends. Ask again before it runs out to go on. `seconds:0` stops it and turns clicking off. One watch per person: a second one replaces the first. `click` says whether the agent may still click. |
| `screen.shot` | `{}` | `{"image":"<base64>","mime":"image/jpeg","width":1280,"height":800}`. The last picture of this person's watch, or a new one. JPEG when the machine can make one, the longest side at most 1280, with the pointer when the tool can draw it. |
| `screen.let` | `{"click":true}` or `{"click":false}` | `{"click":true,"how":"<short plain instructions for the agent>","command":"/usr/local/bin/vouy-server screen"}`. Clicking is allowed only while this person watches: "Show the screen first, then let it click." otherwise. It ends at most 40 seconds after the last `screen.watch`, when the watch stops, and when the server restarts. |

No screen (no `DISPLAY` and no `WAYLAND_DISPLAY`, or no tool to take the picture): "This server has no screen to look at."

How the picture is taken: on a Mac `screencapture -x -C` and `sips` to make it smaller; on Linux the first of `grim` (Wayland), `spectacle`, `gnome-screenshot`, `scrot` and `import` that works, and `ffmpeg` to make it smaller when it is there. The files made on the way are private to the server and removed at once.

### The agent's hands

The agent of a task started on the phone has no mouse and keyboard tool of its own, so the phone attaches `how` as a small text file to the next message. It names one command of the server program, with its full path:

```
/usr/local/bin/vouy-server screen look /tmp/vouy-screen.jpg
/usr/local/bin/vouy-server screen click 0.5 0.5
/usr/local/bin/vouy-server screen double 0.5 0.5
/usr/local/bin/vouy-server screen type 'words to type'
/usr/local/bin/vouy-server screen key enter
/usr/local/bin/vouy-server screen scroll down
```

x and y go from 0 to 1 across the picture. `key` takes one letter or number, or `enter`, `tab`, `space`, `backspace`, `delete`, `escape`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, with `ctrl+`, `alt+`, `shift+` or `cmd+` before it. `look` saves a picture (a file that ends in .jpg) and works whenever the switch is on. Everything else answers "Only looking. Ask the person to let you click." unless clicking is allowed. The server keeps that in `screen.json` in its data folder, readable only by the server (and, when the server starts the engine as another user, by that user's group).

On a Mac it clicks with `osascript` (JavaScript for Automation, mouse events through Core Graphics) and types through System Events. The values reach the script as arguments, never inside its text. On Linux it uses `xdotool`, else `ydotool`; with neither it says "This server can't click or type: it needs xdotool or ydotool."

While clicking is on, and only during that call, the phone answers a permission request "allow once" by itself when the command is exactly one of these: the full path, a known verb, numbers from 0 to 1, a key name, a single quoted text without `'`, a picture file named `/tmp/vouy-screen*.jpg`, and nothing else. The request must be a plain run: its input holds only the command and `action` run, `cwd`, `description` or a time limit, never another shell, profile or setting. Turning clicking off stops this at once on the phone, even before the server answers. Any command with `;`, `|`, `&`, `$`, a backtick, `<`, `>` or a new line is asked as usual. It never picks an "always" choice.

What a Mac needs: in System Settings, Privacy and Security, allow **Screen Recording** (to see the screen) and **Accessibility** (to click and type) for the program that runs the server, for example Terminal or the service that starts it.

## studio

The things Vouy made, kept as ordinary project files the desktop also opens: sheets (`.csv`, `.tsv`), documents (`.md`), whiteboards (`*.vouyboard.json`), designs (`.svg`, `.html`) and 3D models (`.stl`, `.obj`, `.glb`, `.gltf`).
Send `{"id":1,"op":"studio.<verb>", ...}`. Paths are absolute and must be inside the work folder. Times are unix seconds.

### List (XStudio)

`studio.list` `{"kind":"sheet","cwd":"/work/aurora"}` (both optional; `kind` is `sheet`, `doc`, `board`, `design` or `model`) →

```json
{"items":[
  {"path":"/work/aurora/budget.csv","kind":"sheet","name":"Budget 2027","project":"aurora","place":"aurora/budget.csv","at":1798710000,"size":412,
   "preview":{"cells":[["Item","Q1","Q2"],["Hosting","420","440"],["Tools","310","310"],["Travel","900","0"],["Design","1200","800"],["Training","0","500"]]}},
  {"path":"/work/aurora/release-notes.md","kind":"doc","name":"Release notes","project":"aurora","place":"aurora/release-notes.md","at":1798709000,"size":530,
   "preview":{"title":"Aurora 0.4.2","lines":["This version fixes signing in and makes the app feel quicker to touch.","## What changed","You go back to your page after login."]}},
  {"path":"/work/site/pricing.vouyboard.json","kind":"board","name":"Pricing page","project":"site","place":"site/pricing.vouyboard.json","at":1798400000,"size":2100,
   "preview":{"box":[40,40,760,1240],"items":[{"kind":"note","x":44,"y":244,"w":276,"h":200,"hex":"#e8c04a","fill":true}]}},
  {"path":"/work/site/poster.svg","kind":"design","name":"Poster","project":"site","place":"site/poster.svg","at":1798300000,"size":1800,
   "preview":{"svg":"<svg ...>...</svg>"}},
  {"path":"/work/shop/bracket.stl","kind":"model","name":"Shelf bracket","project":"shop","place":"shop/bracket.stl","at":1798200000,"size":68000,
   "preview":{"triangles":1240,"size":[120,80,30]}}
],"cut":false}
```
- Newest first, at most 500. `name`: a board's title, else the file name without its ending, with `-` and `_` as spaces and a capital first letter.
- Sheet previews show worked-out values (formulas already computed), 6 rows by 3 columns. Board previews have up to 40 items (`box` is `[x, y, width, height]` of the whole board). An SVG preview is the whole SVG when under 64 KB, else `null`. Models give their triangle count and size along x, y and z in the file's units (millimetres for STL in practice).

### Read one (XSheet, XDoc, XBoard, XDesign, XModel3)

`studio.read` `{"path":"/work/aurora/budget.csv"}` → always `{"path","kind","name","project","place","at","stamp", ...kind fields}`. `stamp` goes back with an edit, so a change made on the computer meanwhile is never overwritten.

**sheet**
```json
{"kind":"sheet","name":"Budget 2027","place":"aurora/budget.csv","stamp":"9f2c...","rows":9,"cols":4,
 "text":[["Item","Q1","Q2","Q3"],["Hosting","420","440","460"],...,["Total","=SUM(B2:B8)","=SUM(C2:C8)","=SUM(D2:D8)"]],
 "shown":[["Item","Q1","Q2","Q3"],["Hosting","420","440","460"],...,["Total","5080","2200","2660"]],
 "cut":false}
```
`text` is what each cell holds (a formula starts with `=`), `shown` what it works out to. Errors show as `#DIV/0!`, `#REF!`, `#NAME?`, `#VALUE!`, `#CYCLE`, `#ERROR`. Formulas: `+ - * /`, parentheses, cell refs (`$A$1`), ranges, `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`. At most 5,000 rows and 200 columns are sent (`cut` says so).

**doc**
```json
{"kind":"doc","name":"Release notes","text":"# Aurora 0.4.2\n...","blocks":[
  {"type":"h1","text":"Aurora 0.4.2","line":0},
  {"type":"p","text":"This version fixes signing in and makes the app feel quicker to touch.","line":2},
  {"type":"h2","text":"What changed","line":4},
  {"type":"bullet","text":"You go back to your page after login.","line":5},
  {"type":"check","text":"Tests pass","done":true,"line":10},
  {"type":"check","text":"Pictures for the site","done":false,"line":12}]}
```
Block types: `h1`, `h2`, `h3`, `p`, `bullet`, `number` (with `n`), `check` (with `done`), `quote`, `code` (with `lang`), `rule`, `image` (with `src`). `line` is where the block starts in `text` (0-based).

**board**
```json
{"kind":"board","name":"Pricing page","title":"Pricing page","items":[
  {"id":"i1","kind":"note","x":44,"y":244,"w":276,"h":200,"text":"Read the old page","color":"yellow","hex":"#e8c04a","fill":false},
  {"id":"i5","kind":"arrow","from":[326,344],"to":[456,428],"text":"","color":"ink","hex":"#ededed"},
  {"id":"i9","kind":"pen","points":[[90,700],[60,900],[80,1070]],"color":"yellow","hex":"#e8c04a"},
  {"id":"i10","kind":"text","x":104,"y":1064,"w":260,"h":80,"text":"Do we keep the yearly toggle?","color":"yellow","hex":"#e8c04a"}],
 "box":[40,240,708,1000]}
```
An empty board has `"items":[]` and `"box":[0,0,0,0]`, also in `studio.list` previews; `items` is never null. Kinds: `box`, `ellipse`, `text`, `note` (x, y, w, h), `arrow` (from, to), `pen` (points). Units are pixels, y goes down, later items are on top. Colours: `ink`, `red`, `orange`, `yellow`, `green`, `blue`, `purple` or `#rrggbb`; `hex` is the colour to paint. Items of a kind this version can't draw come as `{"id","kind":"unknown"}`; leave them alone. A drawable item that has no id or shares one gets `i<n>` the way the desktop gives it, and that id is written to the file with the next edit.

**design**
```json
{"kind":"design","format":"svg","name":"Poster","svg":"<svg ...>","width":800,"height":1120,
 "layers":[{"layer":0,"tag":"rect","fill":"#ff5a36"},{"layer":1,"tag":"text","text":"Open all night","fill":"#ffe6d5"},{"layer":2,"tag":"circle","fill":"#ffcc5c"}]}
```
`width` and `height` are 0 when the file gives no size: draw it square. `format` `html` sends `html` (the page) and no layers. Draw `svg` natively or in a web view; `layers` are the shapes and words in drawing order.

**model**
```json
{"kind":"model","format":"stl","name":"Shelf bracket","triangles":1240,"size":[120,80,30],"min":[0,0,0],
 "mesh":{"positions":[0,0,0, 120,0,0, ...],"indices":[0,1,2, ...]},
 "file":"c29saWQg...","mime":"model/stl"}
```
`mesh` is sent for STL and OBJ up to 100,000 triangles (positions are x, y, z floats, shared; indices name points, three per triangle). Otherwise `file` is the model file itself in base64, up to 8 MB: GLB and glTF always come this way (a glTF that points at other files sends just the `.gltf`). When neither fits, `note` says so; `studio.export` still gives the file.

### Change one

`studio.edit` `{"path":"...","stamp":"9f2c...", ...}` → the same answer as `studio.read`, after the change. `stamp` is required (from the last `read` or `edit`). Wrong stamp: "This changed on the computer. Open it again." No stamp: "Open it again before you change it." Only the changed part of the file is rewritten: other rows, lines, line endings and unknown board fields stay as they were.

| kind | fields |
|---|---|
| sheet | `{"cell":"C9","text":"=SUM(C2:C8)"}` (formulas are worked out again in the answer). A cell past the end grows the sheet. |
| doc | `{"line":10,"done":true}` ticks a checklist item; `{"line":5,"text":"You go back to your page."}` changes a block's line; `{"text":"# whole new text"}` replaces it all. |
| board | `{"add":[{"kind":"note","x":40,"y":40,"text":"New","color":"blue"}],"change":[{"id":"i1","x":60,"y":250}],"remove":["i5"],"title":"Pricing"}` (any of them). Move = change `x`/`y` (or `from`/`to`, or `points`); a field set to `null` is removed. |
| design (svg) | `{"layer":1,"text":"Open late"}` and or `{"layer":0,"fill":"#2255ff"}` |

Models and HTML designs are not edited here; ask Vouy in the task.

**Sheet rows and many cells in one edit.** A sheet edit may carry any of these; they are done in this order, then the answer is the sheet after all of them:

| field | what it does |
|---|---|
| `"insert_row": 4` | puts an empty row in as row 4 (rows count from 1; one past the last row adds at the end). Formulas pointing at row 4 or below move down with it, the way the desktop does it. |
| `"delete_row": 4, "count": 2` | removes rows 4 and 5 (`count` is 1 when left out, else a whole number from 1). Formulas move up; a reference to a removed cell becomes `#REF!`, a range shrinks. A sheet keeps at least one row. |
| `"sort": {"col": "B", "down": false, "header": true}` | sorts whole rows by what column B works out to: numbers first, then words (any case), empty cells last in both directions. `header` (on unless false) keeps row 1 where it is; rows at the bottom that hold formulas (totals) stay at the bottom. A formula that reads its own row keeps reading its own row. Written to the file. |
| `"cells": [{"cell": "A4", "text": "Travel"}, {"cell": "B4", "text": "90"}]` | changes up to 5,000 cells at once (at least one). |
| `"cell": "C9", "text": "..."` | one cell, as before. |

Adding a row before a total: `{"insert_row": 8, "cells": [{"cell": "B9", "text": "=SUM(B2:B8)"}]}` adds the row and points the total at it in one edit.

**Model parts.** A model sent as `mesh` also has `parts`: `[{"name": "Base", "from": 0, "to": 20}, {"name": "Arm", "from": 20, "to": 28}]`, its named pieces (`o` and `g` in OBJ, each `solid` in a text STL), as triangle ranges in `mesh.indices` (`from` included, `to` not). A piece without a name is called `Part 2` and so on. Empty when the model is one piece, when it comes as `file`, or for glTF. At most 500.

**Board corners.** The desktop's board file has no corner size: boxes are drawn with 8 px corners (never more than half the shorter side), so `studio.read` sends no `r`. The phone draws 8 when `r` is missing.

**Comments.** The desktop app keeps no comments for designs or documents, so there are no comment ops. "Comment" on the phone starts a task with Vouy about that design or part.

### Export and share

`studio.export` `{"path":"...","as":"svg"}` → `{"name":"pricing.svg","mime":"image/svg+xml","data":"<base64>"}`. `as` is optional: by default the file itself. Boards can also go out `as:"svg"`, sheets `as:"csv"`. Up to 8 MB.

### Make a new one

`studio.new` `{"cwd":"/work/aurora","kind":"sheet","name":"Budget 2027"}` (`kind`: `sheet`, `doc`, `board`, `design`; `name` optional) → `{"path":"/work/aurora/budget-2027.csv"}`. The file starts like the desktop's new ones. It then shows in `sessions.pages` as written by You (docs and sheets).

## crew: the teammates

Screens: XCrew (list), XScout, XMaker, XCritic, XTester, XWriter, XKeeper (one-to-one chats), XCrewChat (the Everyone chat), XMention (@ picker), XMate (a teammate), XNewMate (new teammate), XTeam (a crew task), XNewTeam (new crew task), XTalkTo and XTalkAll (calls).

The same teammates, chat and crew tasks as the desktop app (`~/.vouy/crew.json`, `~/.vouy/crew/relay.json`, `~/.vouy/crew/conversation.jsonl`, `~/.vouy/crew/relays/`). The six ready teammates have ids `crew:scout`, `crew:maker`, `crew:critic`, `crew:tester`, `crew:writer`, `crew:keeper`; teammates a person made have plain ids like `pixel`. In an organization every member has a crew of their own.

Answers really run the engine through the hub, as tasks with that teammate's rules: a chat answer may only read; a crew task leg may do what the teammate is allowed to.

Calls (XTalkTo, XTalkAll) use the same ops: the phone turns speech into text, sends it with `crew.send`, and reads the answer aloud.

Times are unix seconds.

### A teammate

```json
{
  "id": "crew:scout",
  "name": "Scout",
  "job": "Looks things up",
  "rules": "Read the code, keep it short",
  "model": null,
  "access": "read",
  "allowed": "Only read",
  "first": true,
  "look": "scout",
  "colour": "#E8772E",
  "hats": {"head": "goggles", "face": null, "neck": null, "feet": null},
  "fur": "fur-orange",
  "state": "working",
  "doing": "Searching support mail",
  "last": {"text": "Searching support mail", "from": "crew:scout", "at": 1798709880},
  "unread": 0,
  "ready": true
}
```

- `job`: what it does, short ("Looks things up"). `rules`: what the person asked of it.
- `model`: a model id, or null for "Same as the task".
- `access`: `read` (Only read), `edit` (Can edit files), `full` (Can do anything). The ready ones start as the desktop has them: Maker, Tester and Writer `edit`, the rest `read`.
- `first`: "May write to you first".
- `look`: the desktop's look string; `fur` and `hats` are the same taken apart, for the picture. `colour` is the fur colour.
- `state`: `idle` or `working`. `doing` is what it does right now, or null.
- `last`: the last message in its one-to-one chat (or null). `unread`: its messages there the person has not seen.
- `ready`: one of the six ready teammates.

### A message

```json
{
  "id": "msg-1798709280000-3",
  "from": "crew:maker",
  "name": "Maker",
  "text": "Sure, it's one file and the old price list. I've set up a crew task. It can start when I'm done with pricing.html.",
  "at": 1798709280,
  "reply_to": null,
  "mentions": [],
  "steps": {"said": "Read 2 files", "list": [{"title": "Read pricing.html", "kind": "read", "ok": true}, {"title": "Read prices.json", "kind": "read", "ok": true}]},
  "card": {"kind": "task", "goal": "Bring the toggle back", "project": "site", "people": [{"id": "crew:maker", "name": "Maker", "look": "maker"}, {"id": "crew:tester", "name": "Tester", "look": "tester"}], "started": null}
}
```

- `from`: `you`, or a teammate id. `name` is ready to show ("You" for the person).
- `mentions`: teammate ids called with @ in it (the phone colours `@Scout`).
- `steps`: what the teammate did before answering, or null. `said` is ready to show.
- `card`, or null. Kinds:
  - `task`: a crew task offered. "Start" calls `crew.task_new` with `from` set to this message id; "Change it" opens XNewTeam filled in. `started` is the task id once started.
  - `choices`: `{"kind": "choices", "choices": ["Logging in no longer loses your page", "Aurora 0.4.2 keeps your place"]}`. Tapping one calls `crew.pick`.
  - `checks`: `{"kind": "checks", "checks": [{"label": "iPhone SE", "detail": "4.7 inch", "ok": true}]}`
  - `note`: `{"kind": "note", "title": "Use Geist on the site", "at": 1797638400}` (a decision it saved).
  - `pictures`: `{"kind": "pictures", "pictures": [{"path": "shots/price-now.png", "label": "Now"}, {"path": "shots/price-better.png", "label": "Better"}], "project": "site"}` (paths inside the crew's project; fetch them with the files area). A teammate shows one by writing `[[picture:path|label]]`; the server keeps only png, jpg, gif or webp files up to 8 MB that really are inside the project, at most 4.

### Ops

#### crew.list

Request: `{}`

```json
{
  "mates": [
    {"id": "crew:scout", "name": "Scout", "job": "Looks things up", "...": "a teammate"},
    {"id": "crew:maker", "name": "Maker", "job": "Builds it", "...": "a teammate"}
  ],
  "everyone": {"count": 6, "last": {"text": "Fine by me", "from": "crew:critic", "name": "Critic", "at": 1798709880}, "unread": 3},
  "tasks": 1,
  "project": "site"
}
```

`tasks` is how many crew tasks are running. `project` is the crew's project (null when none is set).

#### crew.mate

Request: `{"mate": "crew:scout"}`. Answer: a teammate.

#### crew.chat

Reads a one-to-one chat or the Everyone chat, and marks it seen.

Request: `{"with": "crew:scout"}` or `{"with": "everyone"}`. Optional `before` (a message id) for older ones, `limit` (default 60, at most 200).

```json
{
  "with": "crew:scout",
  "messages": [{"...": "messages, oldest first"}],
  "more": false,
  "answering": [{"id": "crew:scout", "name": "Scout", "doing": "Searching support mail"}],
  "count": 6
}
```

`answering` lists who is writing an answer right now (the spinner line and the stop button). `count` is how many teammates are in the Everyone chat.

#### crew.send

`model` may name a model for this answer only; without it the teammate's own model answers.

Request: `{"to": "crew:scout", "text": "did anyone ask for it back?"}` or `{"to": "everyone", "text": "@Scout can you tell the others about the yearly toggle?", "reply_to": null}`

Optional `files`: up to 8 paths of files on the server, usually ones the phone just sent with `files.upload`: `{"to": "crew:maker", "text": "use this", "files": ["/work/site/.vouy/uploads/Price idea.png"]}`. Each must be a file inside the projects; it is added to the message as `@/work/site/.vouy/uploads/Price idea.png`, so the teammate can open it.

Answer at once: `{"message": {...the person's message...}, "answering": ["crew:scout"]}`

In the Everyone chat, the teammates named with @ answer (`@everyone` calls the whole crew, at most 4); without a name the one the words are about answers. In a one-to-one chat that teammate answers. News comes as answers arrive. At most 6000 characters.

#### crew.pick

Picks one of a `choices` card. Request: `{"message": "msg-...", "choice": "Aurora 0.4.2 keeps your place"}`. Sends the choice as the person's answer in that chat. Answer: like `crew.send`.

#### crew.stop

Stops the answers being written in a chat. Request: `{"with": "crew:scout"}`. Answer: `{}`

#### crew.new

Request:

```json
{"name": "Pixel", "job": "Draws icons", "rules": "Keep the shapes simple", "fur": "fur-teal", "hats": {"head": "beanie", "face": null, "neck": null, "feet": null}, "model": null, "access": "read", "first": true}
```

`look` (a look string) may be sent instead of `fur` and `hats`. Answer: a teammate.

#### crew.edit

Request: `{"mate": "crew:scout", ...any of name, job, rules, fur, hats, look, model, access, first}`. Only the given fields change. The job of a ready teammate stays its own. Answer: a teammate. `first: false` means that teammate does not open a chat with the line that says a crew task ended, as on the desktop; its notes on each step of the task still come.

#### crew.remove

Request: `{"mate": "pixel"}`. A ready teammate is only put away and comes back with `crew.bring`; what anyone wrote stays in the chat. Answer: `{}`

#### crew.bring

Request: `{"mate": "crew:keeper"}`. Answer: a teammate.

#### crew.away

The ready teammates that were put away with `crew.remove`, to bring one back with `crew.bring`. Request: `{}`

```json
{"mates": [{"id": "crew:keeper", "name": "Keeper", "job": "Remembers decisions", "look": "keeper", "ready": true, "...": "a teammate"}]}
```

Empty `mates` when nobody is put away. Teammates a person made are deleted by `crew.remove`, so they never show here. The phone shows "Keeper is put away" quietly at the end of the Crew list; tapping it opens a sheet with Bring back.

#### crew.looks

What a look can be made of, for XNewMate. Request: `{}`

```json
{
  "colours": [{"fur": "fur-teal", "name": "Teal", "colour": "#1D9F8C"}, {"fur": "fur-orange", "name": "Orange", "colour": "#E0812C"}],
  "head": [{"id": "beanie", "name": "Beanie"}, {"id": "cap", "name": "Cap"}],
  "face": [{"id": "glasses", "name": "Glasses"}],
  "neck": [{"id": "scarf", "name": "Scarf"}],
  "feet": [{"id": "shoes", "name": "Sneakers"}]
}
```

#### crew.tasks

Request: `{}`

```json
{"tasks": [{"id": "relay-1798708320000", "title": "One pricing page", "goal": "Merge the two pricing pages.", "project": "site", "state": "running", "started": 1798708320, "now": "Maker", "people": 5}], "cut": false}
```

Newest first, at most 50.

#### crew.task

Request: `{"task": "relay-1798708320000"}`

```json
{
  "id": "relay-1798708320000",
  "title": "One pricing page",
  "goal": "Merge the two pricing pages.",
  "project": "site",
  "state": "running",
  "reason": "",
  "started": 1798708320,
  "people": [
    {"id": "crew:scout", "name": "Scout", "look": "scout", "state": "done", "said": "Compared both pages, 6 notes", "doing": null, "seconds": 48, "files": []},
    {"id": "crew:maker", "name": "Maker", "look": "maker", "state": "working", "said": "", "doing": "Building pricing.html", "seconds": null, "files": []},
    {"id": "crew:tester", "name": "Tester", "look": "tester", "state": "next", "said": "Tries it on a phone", "doing": null, "seconds": null, "files": []},
    {"id": "crew:critic", "name": "Critic", "look": "critic", "state": "waiting", "said": "Says yes or sends it back", "doing": null, "seconds": null, "files": []},
    {"id": "crew:writer", "name": "Writer", "look": "writer", "state": "waiting", "said": "Writes up what changed", "doing": null, "seconds": null, "files": []}
  ],
  "files": ["pricing.html"],
  "session": "s-77d1"
}
```

- task `state`: `running`, `paused`, `done`, `stopped`. `reason` says why it stopped.
- leg `state`: `done`, `working`, `next`, `waiting` (later), `blocked` (sent the work back), `failed`, `stopped`, `unsure` (gave no clear verdict). `said` is the leg's own note when it ran, else what that teammate will do. `session` is the leg running now.

#### crew.task_new

Starts a crew task. Request:

```json
{"goal": "Bring the yearly toggle back, but start on monthly.", "title": "", "people": ["crew:maker", "crew:tester"], "project": "site", "from": null}
```

People run in the order given (1 to 8). `from` is the message id of a `task` card, when it came from one; then `goal`, `people` and `project` may be left out. Answer: a crew task (as `crew.task`).

#### crew.task_pause

Lets the leg that runs finish, then waits. Request: `{"task": "relay-..."}`. Answer: a crew task, with `"pausing": true` while the running leg still works (news follows when it is `paused`).

#### crew.task_start

Goes on with a paused or stopped task from the leg where it stopped. Request: `{"task": "relay-..."}`. Answer: a crew task. Refused with "This crew task is already running." while the desktop app runs it (its file changed in the last 30 minutes).

#### crew.task_stop

Stops it now. Request: `{"task": "relay-..."}`. Answer: a crew task.

#### crew.task_tell

Tells the crew something. The next leg reads it, and it shows in the Everyone chat. Request: `{"task": "relay-...", "text": "Start on monthly."}`. Answer: `{}`

### How it is saved

A desktop that only has the older per-teammate chat files (`crew/<id>.json`) keeps them: the phone shows them in the Everyone chat, and the first new message copies them into `conversation.jsonl` first, as the desktop does. One-to-one messages are lines of the same `conversation.jsonl` with `"dm": "<teammate id>"` (and `forwarded_to` set on the person's message), so the desktop shows them in its chat too. Cards are extra fields on a message line (`task` and `people`, `choices`, `checks`, `note`, `pictures`). Seen times are in `relay.json` under `phone_seen`. Per-teammate `access` and `first` sit in `relay.json` `characters` for the ready six, and in `crew.json` for the ones a person made.

### News

`{"news": "crew"}` when a message arrived, someone started or stopped writing, a teammate changed, or a crew task moved. It also holds `"with": "crew:scout"` or `"with": "everyone"` for a chat, or `"task": "relay-..."` for a crew task.

### Errors (examples)

- "That teammate isn't there anymore."
- "There is nothing to send."
- "This message is 120 characters too long."
- "A teammate needs a name."
- "Pick who does it."
- "That folder is not in your projects."
- "This crew task is already running."

## flock: several models on one goal

Screen: XFlock (goal, the lead line, parts, board, stop, the people button, composer "Tell the Flock something").

How it works on the server: the lead model splits the goal into one part per chosen model. Each part runs as its own task through the hub, in its own copy of the project (a git worktree on the branch `flock/<flock id>/<part id>`), so parts never step on each other. A part can wait for another one. Parts talk on the board with @names and say `[done]` when finished. When every part is done the lead writes the result, and `flock.merge` merges the parts' branches into the project. A project that is not a git folder runs every part in the project itself, one part at a time, and has nothing to merge.

Saved like the desktop's Flocks in `~/.vouy/flocks.json`, so the desktop shows them too (what only the phone needs, like branches and the result, is in `~/.vouy/flock-phone.json`). The copies live in `~/.vouy/flock/<flock id>/`. A part in its own copy may do anything there; in a folder that is not a git folder a part may only edit files.

Models are the values of the `model` option a task offers (the hub `new` op returns `options`; the one with `category: "model"` lists `options: [{value, name}]`). `model_name` is that option's name, ready to show ("Opus 5.5", "GPT-6"). An empty model means the server's default model.

### A Flock

```json
{
  "id": "flock-19a3f-1",
  "title": "Add card payments to the checkout.",
  "goal": "Add card payments to the checkout.",
  "project": "aurora",
  "status": "running",
  "started": 1798709460,
  "lead": {"model": "opus-5.5", "model_name": "Opus 5.5"},
  "parts": [
    {"id": "payment-form", "name": "Payment form", "model": "opus-5.5", "model_name": "Opus 5.5", "state": "working", "doing": "Writing the card fields", "files": 0, "after": null, "session": "s-31c0"},
    {"id": "receipts", "name": "Receipts", "model": "gpt-6", "model_name": "GPT-6", "state": "done", "doing": "4 files changed", "files": 4, "after": null, "session": "s-31c1"},
    {"id": "tests", "name": "Tests", "model": "gemini-3-pro", "model_name": "Gemini 3 Pro", "state": "waiting", "doing": "Waiting for payment form", "files": 0, "after": "payment-form", "session": null}
  ],
  "board": [
    {"seq": 7, "from": "receipts", "name": "Receipts", "model_name": "GPT-6", "text": "Receipts are ready to merge", "at": 1798709940, "done": true},
    {"seq": 5, "from": "lead", "name": "Lead", "model_name": "Opus 5.5", "text": "Use the euro format from money.ts", "at": 1798709520, "done": false}
  ],
  "result": null,
  "merge": {"can": false, "why": "Two parts are still working."},
  "git": true
}
```

- `status`: `planning` (the lead is splitting the goal), `running`, `ready` (every part is done and the result is written; it can be merged), `merged`, `stopped`, `failed`. A Flock that was planning or running when the server stopped shows as `stopped` (a minute after it started at the earliest), with a Lead post "Vouy stopped while this Flock ran. Start it again if you still need it." When one part fails, the parts still working are stopped too.
- part `state`: `waiting`, `working`, `done`, `failed`, `stopped`. `doing` is one short line about it, ready to show.
- `board` is newest first, at most 100 posts (`more` true in `flock.get` when there were more).
- `result` once ready: `{"text": "Card payments work at checkout. ...", "files": ["src/pay/form.ts", "src/pay/receipt.ts"]}`.
- `merge.can` says if the merge button can be used; `why` says why not, in one sentence.
- `session`: open the part like any task with the hub `open` op to watch it.

### Ops

#### flock.list

Request: `{}`

```json
{"flocks": [{"id": "flock-19a3f-1", "title": "Add card payments to the checkout.", "status": "running", "started": 1798709460, "parts": 3, "project": "aurora", "lead_name": "Opus 5.5"}]}
```

Newest first, the person's own Flocks only.

#### flock.get

Request: `{"flock": "flock-19a3f-1"}`. Answer: a Flock (above) plus `"more": false`.

#### flock.start

Request:

```json
{"goal": "Add card payments to the checkout.", "project": "aurora", "lead": "opus-5.5", "models": ["opus-5.5", "gpt-6", "gemini-3-pro"]}
```

`models` holds one model per part (1 to 6; empty means three parts on the lead's model). Answer at once: a Flock with status `planning`. News follows as it moves.

#### flock.say

Tells the Flock something. `@part-id`, `@Part name` or `@all` names who must read it; without a name every part reads it. A part that already finished works again when a post names it while the Flock runs (at most three times).

Request: `{"flock": "flock-19a3f-1", "text": "@tests use the sandbox card numbers"}`. Answer: `{"seq": 8}`

#### flock.stop

Stops every part that is working. Request: `{"flock": "flock-19a3f-1"}`. Answer: a Flock with status `stopped`.

#### flock.merge

Merges the parts' branches into the project's current branch, one by one, then removes the copies.

Request: `{"flock": "flock-19a3f-1"}`

Answer: `{"merged": ["payment-form", "receipts", "tests"], "files": 9, "flock": {...}}`

If two parts changed the same lines, nothing is merged and the error says which: "Payment form and Tests change the same lines in src/pay/form.ts. Merge them by hand."

#### flock.delete

Removes a finished or stopped Flock and its copies. Request: `{"flock": "flock-19a3f-1"}`. Answer: `{}`

### News

`{"news": "flock", "id": "flock-19a3f-1"}` whenever a part, the board or the status changed.

### Errors (examples)

- "A Flock needs a goal."
- "Pick between one and six models."
- "That folder is not in your projects."
- "This Flock is not ready to merge yet."
- "That Flock isn't there anymore."
- "The project has changes nobody committed. Commit them first."
- "Stop this Flock first."

## tides: tasks that run on a schedule

Screens: XTides (list, last runs, composer "Tell Vouy what to do and when"), XTide (new or edit sheet).

The server runs Tides itself, on time, while no app is connected. A desktop app on the same machine shares the same saved Tides (`~/.vouy/monitors/tides.json`); whichever of the two holds the runner lock runs them, never both.

Times are unix seconds. `at` is a 24 hour clock time on the server's clock (`zone` is the server's offset from UTC in seconds, so the phone can show the time in its own zone if it wants). Days are 1 Monday to 7 Sunday.

### A Tide row

```json
{
  "id": "tide-2",
  "name": "What changed in aurora",
  "prompt": "Tell me what changed in aurora since yesterday.",
  "repeat": "daily",
  "at": "09:40",
  "days": [],
  "every": 0,
  "when": "Every day at 9:40",
  "on": true,
  "running": true,
  "next": 1798796400,
  "project": "aurora",
  "access": "read",
  "allowed": "Only read",
  "model": null,
  "notify": true
}
```

- `repeat`: `daily` (at `at`), `weekdays` (Monday to Friday at `at`), `days` (the `days` at `at`), `every` (every `every` seconds, for example 7200 for every 2 hours).
- `when`: the schedule in words, ready to show ("Every day at 8:00", "Weekdays at 9:00", "Mon, Wed and Fri at 9:00", "Every 2 hours").
- `on`: false when paused. `next` is null when paused.
- `project`: folder name inside the server's work folder, or null when it runs in the home folder. For a member of an organization null means the work folder itself, never the server's home folder.
- `access`: `read` (Only read), `edit` (Can edit files), `full` (Can do anything). `allowed` is the same in words.
- `model`: a model id, or null for the default.

### A run row

```json
{"tide": "tide-1", "name": "Morning brief", "state": "ok", "started": 1798704000, "ended": 1798704041, "seconds": 41, "session": "s-8f2c", "by": "server"}
```

- `state`: `running`, `ok` or `failed`. `ended` and `seconds` are null while running, and also for a run the desktop app made (it keeps no length).
- `session`: open it like any task with the hub `open` op to read what it did. It is null until the run ends.
- `error`: present on a failed run, one plain sentence.

### Ops

#### tides.list

Request: `{}`

```json
{
  "tides": [
    {"id": "tide-1", "name": "Morning brief", "prompt": "Brief me on mail and calendar.", "repeat": "daily", "at": "08:00", "days": [], "every": 0, "when": "Every day at 8:00", "on": true, "running": false, "next": 1798790400, "project": null, "access": "read", "allowed": "Only read", "model": null, "notify": true},
    {"id": "tide-2", "name": "What changed in aurora", "prompt": "Tell me what changed in aurora since yesterday.", "repeat": "daily", "at": "09:40", "days": [], "every": 0, "when": "Every day at 9:40", "on": true, "running": true, "next": 1798796400, "project": "aurora", "access": "read", "allowed": "Only read", "model": null, "notify": true},
    {"id": "tide-3", "name": "Look for bugs", "prompt": "Look for bugs in the last commits.", "repeat": "every", "at": "", "days": [], "every": 7200, "when": "Every 2 hours", "on": false, "running": false, "next": null, "project": "aurora", "access": "read", "allowed": "Only read", "model": null, "notify": false}
  ],
  "runs": [
    {"tide": "tide-2", "name": "What changed in aurora", "state": "running", "started": 1798710000, "ended": null, "seconds": null, "session": null, "by": "server"},
    {"tide": "tide-1", "name": "Morning brief", "state": "ok", "started": 1798704000, "ended": 1798704041, "seconds": 41, "session": "s-8f2c", "by": "server"}
  ],
  "zone": 3600,
  "runner": "server",
  "cut": false
}
```

`runs` is newest first, at most 20. `runner` is `server` when this server runs them (or will within 20 seconds, because nothing else holds the runner), `desktop` when a desktop app on the same machine holds the runner (it still runs them on time). `cut` is true when there were more runs than shown.

#### tides.new

Request (only `prompt` is needed; the rest has defaults: daily at 09:00, home folder, read, notify on):

```json
{"prompt": "Check the open pull requests and tell me which ones need my review.", "name": "", "repeat": "weekdays", "at": "09:00", "days": [], "every": 0, "project": "site", "access": "read", "model": null, "notify": true}
```

Answer: `{"tide": {...a Tide row...}}`. A missing name becomes the start of the prompt.

#### tides.edit

Request: `{"tide": "tide-2", ...any field of tides.new...}`. Only the given fields change.

Answer: `{"tide": {...}}`

#### tides.set

Turns one on or off. Request: `{"tide": "tide-3", "on": true}`. Answer: `{"tide": {...}}`

#### tides.delete

Request: `{"tide": "tide-3"}`. Answer: `{}`

#### tides.run

Runs it now, whatever its schedule. While a Tide still runs, run now is refused and a scheduled time that comes up is skipped (the next time moves on), so one Tide never runs twice at once. Request: `{"tide": "tide-1"}`. Answer at once: `{"run": {...a run row with state running...}}`. When it ends the server sends news.

#### tides.ask

The composer "Tell Vouy what to do and when". The server reads the time and the repeat from the words and makes a Tide of the rest. No model is used for this.

Request: `{"text": "every weekday at 9 check the open pull requests", "project": "site"}`

Answer: `{"tide": {...}, "heard": "Weekdays at 9:00"}`

It understands: "every day", "daily", "each morning" (08:00), "every evening" (18:00), "weekdays", "every monday", "on mon and fri", "every 2 hours", "every hour", "every 30 minutes", and times like "at 9", "9:40", "9am", "8.30 pm". Without a time it uses 09:00; without a repeat, every day.

### News

`{"news": "tides"}` when a Tide or a run changed on its own. When a run ends and the Tide has `notify` on, the news also holds what to tell:

```json
{"news": "tides", "done": {"tide": "tide-1", "name": "Morning brief", "ok": true, "session": "s-8f2c", "seconds": 41}}
```

`notify` only decides whether this news holds `done`. A phone that is not connected hears nothing from it; push to a phone that is away belongs to the push area.

Weekdays and some days are saved in the same file as `"every": "weekdays 09:00"` or `"every": "mon,wed,fri 09:00"`. The desktop app lists them but does not run them, so this server runs those itself under its own lock (`~/.vouy/tides-days.lock`). Run history is kept in `~/.vouy/tides-runs.json` (50 runs) and the notify switch in `~/.vouy/tides-phone.json`.

### Errors (examples)

- "A Tide needs something to do."
- "That Tide isn't there anymore."
- "This Tide is running now."
- "Too many Tides. Remove one first." (16 at most, as on the desktop)
- "That folder is not in your projects."
- "The time must look like 09:00."
- "Pick at least one day."
- "Every must be between 1 minute and 30 days."

## knows: what Vouy knows and uses

Memory, skills, helpers, rules files, hooks, connectors and slash commands.
Screens: XExt, XSkills, XHelpers, XHooks, XMcp, XMemory, XCommands, XAttach.

Same files as the desktop app and the engine: `~/.vouy/vouy.db` (memories),
`~/.vouy/skills`, `~/.claude/skills`, `~/.agents/skills`, `~/.vouy/agents`,
`AGENTS.md`, `~/.vouy/hooks.json`, `<project>/.vouy/hooks.json`, `~/.vouy/mcp.json`,
`<project>/.mcp.json`, `~/.vouy/settings.json`.

`project` is always a folder name inside the server's work folder ("aurora"),
never a path. Times are unix seconds. Lists stop at 500 rows and then say
`"cut": true`.

The field `id` is taken by the envelope, so asks name things by `memory`,
`skill`, `rule`, `hook` or `connector`.

Organizations: every member can read, except memory, which is the owner's and
needs an admin (`{"error": "Only an admin can see what Vouy remembers on this server."}`).
Changing anything needs an admin. A
member who tries gets `{"error": "Only an admin can change this."}`. A phone
connected by link counts as the owner.

### Memory (XMemory)

#### knows.memory
Ask: `{"place": "project", "project": "aurora"}`. `place` is `"everywhere"`
(memories for every project), `"project"` (only this project's), or
`"others"` (other projects' memories, each with its `project`).

```json
{"on": true, "cut": false, "items": [
  {"id": 41, "text": "Ask before pushing to main", "on": true, "from": "said", "at": 1766966400, "project": "aurora"},
  {"id": 40, "text": "No exclamation marks in copy", "on": true, "from": "learned", "at": 1766880000, "project": "aurora"},
  {"id": 38, "text": "Staging is at staging.aurora.test", "on": true, "from": "added", "at": 1766793600, "project": "aurora"},
  {"id": 31, "text": "Use tabs, not spaces", "on": false, "from": "learned", "at": 1766534400, "project": "aurora"}
]}
```
`on` at the top: memory is on at all. `from`: `"said"` (you said it in a
chat: "You said this on Monday"), `"added"` (you added it yourself: "You added
this"), `"learned"` (Vouy learned it while working: "Learned from the
project"), `"setup"` (from setting up Vouy). An item with `"on": false` reads
"You turned this off". `project` is null for everywhere memories.

#### knows.memory_add
Ask: `{"text": "Staging is at staging.aurora.test", "project": "aurora"}`. Leave out `project` for everywhere.
Answer: `{"item": {"id": 38, "text": "...", "on": true, "from": "added", "at": 1766793600, "project": "aurora"}}`.
Keys, tokens and passwords are refused: `{"error": "Vouy doesn't keep keys, tokens or passwords in memory."}`.

#### knows.memory_edit
Ask: `{"memory": 38, "text": "Staging is at staging2.aurora.test"}`. Answer: `{"item": {...}}`.

#### knows.memory_set
Ask: `{"memory": 31, "on": true}`. Answer: `{}`.

#### knows.memory_delete
Ask: `{"memory": 31}`. Answer: `{}`.

#### knows.memory_all
Ask: `{"on": false}` turns memory off for every task. Answer: `{}`.

### Skills (XSkills, XAttach "5 on this server")

#### knows.skills
Ask: `{}`.
```json
{"count": 3, "total": 5, "cut": false, "items": [
  {"id": "vouy/release-notes", "name": "release-notes", "title": "Release notes", "about": "Plain notes from the last commits", "on": true, "where": "Vouy"},
  {"id": "vouy/phone-check", "name": "phone-check", "title": "Look at it on a phone", "about": "Checks a page at small sizes", "on": true, "where": "Vouy"},
  {"id": "claude/tidy-photos", "name": "tidy-photos", "title": "Tidy photos", "about": "Renames and sorts them", "on": true, "where": "Claude"},
  {"id": "vouy/tests-first", "name": "tests-first", "title": "Write tests first", "about": "A failing test before each fix", "on": false, "where": "Vouy"},
  {"id": "agents/check-links", "name": "check-links", "title": "Check links", "about": "Opens every link on a page", "on": false, "where": "Agents"}
]}
```
`count` counts the skills that are on, `total` all of them. `title` comes from the skill's name
written as words. `where`: which folder it is in (Vouy `~/.vouy/skills`,
Claude `~/.claude/skills`, Agents `~/.agents/skills`).

#### knows.skill
Ask: `{"skill": "vouy/release-notes"}`. Answer: `{"id": "...", "title": "Release notes", "about": "...", "on": true, "text": "---\nname: release-notes\n...", "cut": false, "files": 3}`.

#### knows.skill_set
Ask: `{"skill": "vouy/tests-first", "on": true}`. Answer: `{"id": "vouy/tests-first"}`. Off moves the
folder next door into `skills-off`, so no engine loads it; on moves it back.
For a skill in `~/.claude/skills` or `~/.agents/skills` this hides it from other
tools that read that folder too.

#### knows.skill_add
Ask: `{"from": "https://github.com/sam/release-notes"}` (a git link: https, git@, or
`github.com/sam/release-notes` without `https://`, as on the desktop) or
`{"from": "aurora/tools/my-skill"}` (a folder inside the work folder with a SKILL.md).
Answer: `{"added": ["release-notes"]}`. Needs git on the server for links; without it:
`{"error": "This server has no git, so it can't fetch skills from a link."}`.

#### knows.skill_delete
Ask: `{"skill": "vouy/tests-first"}`. Answer: `{}`. The folder goes to `~/.vouy/trash`.

### Helpers (XHelpers top part)

#### knows.helpers
Ask: `{}`.
```json
{"cut": false, "items": [
  {"name": "test-writer", "title": "Test writer", "about": "Writes tests for new code", "model": null, "model_title": null, "effort": "high", "where": "yours", "project": null},
  {"name": "reviewer", "title": "Reviewer", "about": "Reads changes, never edits", "model": null, "model_title": null, "effort": null, "where": "yours", "project": null},
  {"name": "translator", "title": "Translator", "about": "Translates copy", "model": "ollama/qwen3-coder", "model_title": "Qwen 3 Coder", "effort": null, "where": "project", "project": "aurora"}
]}
```
`where`: `"yours"` (`~/.vouy/agents`, can be changed) or `"project"` (the
project's `.vouy/agents`, read only from here). The phone shows "Uses <model_title>"
when `model` is set, else `about`. A project's `.vouy` that links outside the
project is skipped. `working`: see below.

#### knows.helper
Ask: `{"name": "reviewer"}` (add `"project": "aurora"` for a project helper).
Answer: `{"name": "reviewer", "title": "Reviewer", "about": "Reads changes, never edits", "model": null, "model_title": null, "effort": null, "tools": ["read_file", "grep_files"], "prompt": "You review changes...", "where": "yours", "project": null}`.
`tools` is null when the helper has every tool its task has.

#### knows.helper_save
Ask: `{"name": "reviewer", "about": "Reads changes, never edits", "model": null, "effort": "high", "prompt": "You review...", "new": false}`.
Leave out a field to keep it. `"model": null` or `"effort": null` clears it. `new: true`
makes a new one and fails if the name is taken. A new helper needs `about` (the engine
won't load a helper without one): `{"error": "Say in a few words what the helper does."}`.
Names: small letters, digits, `-`, `_`, at most 64, not `main` or `agent`.
Answer: the helper as in `knows.helper`.

#### knows.helper_delete
Ask: `{"name": "reviewer"}`. Answer: `{}` (moved to `~/.vouy/trash`).

### Rules files (XHelpers "Rules Vouy follows")

#### knows.rules
Ask: `{}`.
```json
{"items": [
  {"id": "everywhere/AGENTS.md", "place": "everywhere", "file": "AGENTS.md", "lines": 12, "used": true, "exists": true},
  {"id": "aurora/AGENTS.md", "place": "aurora", "file": "AGENTS.md", "lines": 34, "used": true, "exists": true},
  {"id": "umbrella/CLAUDE.md", "place": "umbrella", "file": "CLAUDE.md", "lines": 8, "used": false, "exists": true}
]}
```
`used`: the engine reads this file (AGENTS.md, VOUY.md, vouy.md). CLAUDE.md is
listed so you can read or copy it, but Vouy doesn't read it. `everywhere/AGENTS.md`
is always listed, with `"exists": false, "lines": 0` when there is none yet.

#### knows.rule
Ask: `{"rule": "aurora/AGENTS.md"}`. Answer: `{"id": "aurora/AGENTS.md", "text": "# Rules\n...", "lines": 34, "cut": false}`.
A file that isn't there yet answers `"text": "", "lines": 0`. A file that is a link
to somewhere outside its folder is never read or written:
`{"error": "That file points somewhere else, so Vouy left it alone."}`.

#### knows.rule_save
Ask: `{"rule": "aurora/AGENTS.md", "text": "# Rules\n- ..."}`. Makes the file if it isn't there.
Allowed names: AGENTS.md, VOUY.md, vouy.md, CLAUDE.md. At most 1 MB.
Answer: `{"id": "aurora/AGENTS.md", "lines": 35}`.

### Hooks (XHooks)

#### knows.hooks
Ask: `{}`.
```json
{"on": true,
 "asks": [
  {"project": "aurora", "id": "e6e10214a5f7", "when": "Before each command", "event": "PreToolUse", "command": "./scripts/check.sh", "script": "scripts/check.sh", "lines": 9, "servers": ["aurora-db"]}
 ],
 "items": [
  {"id": "2708bdae0dfa", "when": "When a task is done", "event": "Stop", "command": "paplay done.oga", "project": null, "on": true, "state": "trusted"},
  {"id": "08f91dad29c0", "when": "After each edit", "event": "PostToolUse", "command": "cargo fmt", "project": "aurora", "on": true, "state": "trusted"}
 ],
 "problems": []}
```
`on`: hooks run at all (`experimental.hooks`). `asks`: hooks a project wants to
add that wait for you ("aurora wants to add a hook"). `script` is set when the
command runs a file of the project, with its line count. `servers`: the project's
connectors (from its `.mcp.json`) that wait for approval; trusting the project lets
them in too, so the phone says so ("Also lets in aurora-db"). Empty when none. `items`: your hooks
(`project` null) and project hooks you trusted. `state`: `trusted`,
`waiting` (your own changed hook file waits for trust), `disabled`.
`problems`: plain sentences about hook files that can't be read.

#### knows.hook_script
Ask: `{"project": "aurora", "hook": "e6e10214a5f7"}`. Answer: `{"path": "scripts/check.sh", "text": "#!/bin/sh\n...", "lines": 9, "cut": false}`.

#### knows.hook_trust
Ask: `{"project": "aurora"}` ("Trust it"). Trusts the project folder as `vouy hook trust`
does: its hooks, the connectors in its `.mcp.json` (see `servers`), and your own
changed hook files. Leave out `project` to trust only your own hook files. Answer: `{}`.

#### knows.hook_keep_off
Ask: `{"project": "aurora"}` ("Keep it off"). Turns off that project's waiting hooks,
so they stop asking. Answer: `{}`.

#### knows.hook_set
Ask: `{"hook": "2708bdae0dfa", "on": false}`. Your own hooks change in every project;
a project hook needs `"project": "aurora"`. Answer: `{}`.

#### knows.hooks_on
Ask: `{"on": true}`. Answer: `{}`.

### Connectors (XExt, XMcp)

#### knows.connectors
Ask: `{}`.
```json
{"count": 42,
 "items": [
  {"name": "github", "title": "GitHub", "about": "Issues and pull requests", "icon": "github", "state": "ready", "tools": 41, "where": "everywhere", "project": null, "kind": "address", "address": "https://api.githubcopilot.com/mcp/", "on": true, "ask": false, "error": null},
  {"name": "gmail", "title": "Gmail", "about": "Read and write email", "icon": "gmail", "state": "ready", "tools": 9, "where": "everywhere", "project": null, "kind": "command", "address": null, "on": true, "ask": false, "error": null}
 ],
 "popular": [
  {"id": "notion", "title": "Notion", "about": "Pages and notes", "icon": "notion", "group": "Productivity", "can": true},
  {"id": "linear", "title": "Linear", "about": "Issues and plans", "icon": "linear", "group": "Developer", "can": true},
  {"id": "slack", "title": "Slack", "about": "Messages and channels", "icon": "slack", "group": "Communication", "can": true},
  {"id": "gitlab", "title": "GitLab", "about": "Projects and merge requests", "icon": "gitlab", "group": "Developer", "can": false}
 ]}
```
`count`: how many the catalogue has ("Search 42 connectors"). `popular` leaves out
the ones you have. `can: false` means it can't be connected from here yet.
`state`: `ready` (connected), `idle` (set up, starts when a task needs it),
`needs_login`, `waiting` (a project server waits for your approval), `failed`
(see `error`), `off`. `kind`: `address` or `command`. `ask`: Vouy asks before each use.
`title`, `about` and `icon` are filled in for connectors from the catalogue; for
your own they are the name and the address or command. When the engine can't list
connectors at all the answer is an error sentence, not an empty list.

#### knows.connect (live)
Ask: `{"connector": "notion"}` ("Connect" on a popular one).
Answer: `{"name": "notion", "url": "https://mcp.notion.com/authorize?...", "state": "needs_login"}`
when it needs a sign-in, else `{"name": "notion", "url": null, "state": "ready"}`.
If the sign-in can't start (for example the server can't reach Notion), the answer is
an error sentence and the connector that `connect` added is taken away again.
Open `url` in a browser sheet. When the browser ends on an address
(often `http://127.0.0.1:<port>/callback?code=...`, which the phone itself
can't open), send it with `knows.login_finish`.

#### knows.login (live)
Ask: `{"name": "notion"}` (sign in again). Answer as `knows.connect`.

#### knows.login_finish (live)
Ask: `{"name": "notion", "address": "http://127.0.0.1:43121/callback?code=abc&state=xyz"}`.
Answer: `{"name": "notion", "state": "ready"}` or an error sentence. Leave out
`address` to only wait for a sign-in that came back to the server on its own (up to 60 seconds).

#### knows.connector_add
Ask (address): `{"title": "Rain data", "address": "https://rain.example.com/mcp", "project": "umbrella", "ask": true}`.
Ask (command): `{"title": "Files", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "/work"], "project": null, "ask": false}`.
Leave out `project` for every project. Answer: `{"name": "rain-data", "state": "idle", "needs_login": false}`.
`state` as in `knows.connectors`. `needs_login` is true for every address that isn't
ready yet, since the engine only learns about a sign-in when it connects: call
`knows.login`, which answers `"url": null, "state": "ready"` when none is needed.

#### knows.connector_test
Ask: `{"name": "github"}`. Answer: `{"name": "github", "state": "ready", "tools": 41, "error": null}`.

#### knows.connector_set
Ask: `{"name": "github", "on": false}`. Answer: `{}`.

#### knows.connector_ask
Ask: `{"name": "rain-data", "on": true}` (Ask before each use). Answer: `{}`.

#### knows.connector_remove
Ask: `{"name": "rain-data"}`. Answer: `{}`. Removes it and its sign-in.

### Slash commands (XCommands, XAttach "Commands")

#### knows.commands
Ask: `{}`.
```json
{"items": [
  {"name": "compact", "about": "Shorten the chat", "kind": "vouy", "takes": null, "needs": false, "task": true},
  {"name": "review", "about": "Look for mistakes", "kind": "shortcut", "takes": "what to look at", "needs": false, "task": false},
  {"name": "flock", "about": "Several models, one goal", "kind": "app", "takes": "goal", "needs": false, "task": false},
  {"name": "ship", "about": "Test, then commit", "kind": "yours", "takes": "note", "needs": false, "task": false},
  {"name": "release-notes", "about": "Plain notes from the last commits", "kind": "skill", "takes": null, "needs": false, "task": false}
], "cut": false}
```
The order is fixed: first `compact`, `review`, `flock`, `usage`, `doctor`, `permissions` (the six of
XCommands, with these words), then your own commands, the desktop's prompt shortcuts in the desktop's
order (`plan`, `goal`, `forge`, `sites`, `subagents`, `fix`, `test`, `explain`, `commit`, `pr`,
`changelog`, `standup`, `docs`, `design`, `secure`, `speed`, `clean`, `tide`, `attention`), `retry`,
`find` and `today`, the engine's commands, and the skills that are on. A name is listed once; when two share
it, the one that comes first on the desktop wins: your own, then a shortcut, then the engine's, then a
skill. Commands that only make sense on a computer (shortcut keys, themes, the pet window, a terminal,
screenshots) are not listed.
- `kind`: `vouy` (the engine answers it, sent as typed), `shortcut` (the desktop's prompt shortcuts),
  `yours` (from `~/.vouy/commands.json`, only those that start with `/`), `app` (the phone does it
  itself: `flock` opens Flock, `usage` opens Usage, `today` opens what you did on a day, `permissions` opens How Vouy works, `retry` opens
  the Model sheet, switches the task to the model picked and sends the last message again, or says
  so and sends nothing when the task can't use that model or the message had pictures, `find` opens Search limited to
  this task, and with no words lists what you wrote there) or `skill`.
- `takes`: the words that may follow the name, or null. `needs`: true when those words are required.
  `task`: true when it only works in an open task.
- Your own commands are the server owner's: they are listed, and their words used, only for the
  person who signed in with the server's own key. An organization member never gets them, as the
  desktop reads them only on its owner's own computer.

Send one as the text `/name` plus any words after it, in a task's prompt, as typed. The server puts
the desktop's words in front of the message before the engine gets it, each as its own text block
wrapped in `<vouy-command>...</vouy-command>`, exactly as the desktop app does (the words live in
`server/src/phone/commands.rs`; a test checks them against `app/src/commands.rs`; the server gets them
from its own helper op `knows.expand`, which a phone cannot send). Arguments after
the name work, and `{args}` in your own command is replaced by them. One command at the start counts;
`$skill` and `$server` words anywhere add their own words, and `$ls`, `$status`, `$diff`, `$log`,
`$cat`, `$git`, `$run` and your own `$` commands run through the shell tool, as on the desktop. An
unknown `/name` is sent as it is. The chat shows what was typed, also after opening the task again
and on the desktop, which both drop the `<vouy-command>` blocks. A task that is open also lists its
own commands in its updates; the phone adds those it does not have yet under the list.
`/today` (what was done today) is not on the phone: no sheet the app has shows it in the same look.

#### knows.helpers: where a helper is busy
Every row of `knows.helpers` also has `working`: the project of one of your open tasks where
that helper runs right now (as a subagent that works or waits for an answer), else null.
`{"name": "test-writer", ..., "working": "aurora"}`. In an organization only your own tasks count.

#### Memory sources
`from` is only ever `said`, `added`, `learned` or `setup`. Neither the engine nor the desktop app
writes memories learned from your edits, so there is no such source and the phone shows none.

#### knows.hook_add
Ask: `{"event": "PostToolUse", "command": "cargo fmt", "project": null}` (`project`: a project
name, or null for every project). `event` is one of `Stop`, `SubagentStop`, `PreToolUse`,
`PostToolUse`, `UserPromptSubmit`, `SessionStart`, `SessionEnd`, `Notification`, `PreCompact`.
Optional `matcher`; without it `PreToolUse` gets `shell` ("Before each command") and
`PostToolUse` gets `edit_file|write_file` ("After each edit"). `when` from the phone is ignored.
```json
{"hook": {"id": "08f91dad29c0", "when": "After each edit", "event": "PostToolUse", "command": "cargo fmt", "project": null, "on": true, "state": "trusted"}}
```
- Written in the engine's own hook file, the same format Claude Code uses:
  `~/.vouy/hooks.json` for every project, `<project>/.vouy/hooks.json` for one, adding
  `{"matcher": "edit_file|write_file", "hooks": [{"type": "command", "command": "cargo fmt"}]}`
  under `hooks.PostToolUse` and keeping everything else in the file.
- Since you added it yourself it is trusted right away, unless other hooks in that file
  already wait for trust: then it waits with them (`state` `waiting`) and shows in `asks`.
- One line, at most 2000 characters. Admin only in an organization.

#### knows.catalogue
Ask: `{"q": "files"}`. Searches every connector the desktop app offers (and Context7), by
name, what it does and group. An empty `q` lists all of them.
```json
{"count": 42, "q": "files", "items": [
  {"id": "box", "title": "Box", "about": "Files and folders", "icon": "box", "group": "Productivity", "can": false, "added": false},
  {"id": "dropbox", "title": "Dropbox", "about": "Files and folders", "icon": "dropbox", "group": "Productivity", "can": false, "added": false}
 ]}
```
Names that start with the first word come first. `can`: it connects from the phone with
`knows.connect`. `added`: it is already one of your connectors. The phone uses this while
you type in the search; with no search it shows `popular` from `knows.connectors`.

#### Pets

The phone keeps its pets itself (name, colour, how it talks, which one shows, Lock
Screen). The desktop app keeps its pets in its own settings on its own computer. The one
thing they share is whether your pet shows on your computer: see `pet` below.

## pet: your pet on your computer (live)

Screen: XPet, the switch "Show on your computer". The server keeps it per person (the
owner, or each member of an organization) in `pets.json` in its data folder:
`{"owner": {"computer": true}, "member:<id>": {"computer": false}}`.

#### pet.get
Ask: `{}`.
```json
{"computer": true, "computers": 1}
```
- `computer`: your pet shows on your computer. False when it was never set.
- `computers`: how many of your desktop apps are connected to this server and follow
  the switch now. With 0 the phone says under the group that it shows there once Vouy on
  your computer is connected to this server (an older desktop app never connects this way).

#### pet.set
Ask: `{"computer": false}`. Without a true or false: `{"error": "Say on or off."}`.
Answer: the `pet.get` answer, changed. Your phones hear `{"news": "pet"}`.

#### The desktop's side
The desktop app keeps one connection to each server it is connected to, with the same
key it uses for projects there: `{"do": "pet", "key": "..."}`. The server answers
`{"ok": true, "computer": true}` (`null` when it was never set: then the desktop tells it
its own state), and then sends `{"computer": false}` each time the switch changes, except
for the changes that link sent itself. When the person turns pets on or off on the desktop,
it sends `{"computer": true}`. The server closes the link when the key is revoked or the
organization turns the desktop app off. Each
change, and each desktop that comes or goes, sends `{"news": "pet"}` to that person's
phones. In an organization with the desktop app turned off, the answer is
`{"error": "Desktop App access is disabled by your organization admin."}`.

## accounts: AI accounts, models and the default

Screens: XProviders, XOwn, XModel. All ops go over the hub socket as `{"id":1,"op":"accounts.<verb>", ...}`.
Answers are `{"id":1,"ok":{...}}` or `{"id":1,"error":"One plain sentence."}`.

Accounts live in the engine's own files on the server, the same ones the desktop app uses:
`~/.vouy/settings.json` (providers, default), `~/.vouy/keys.json` (keys, sealed), `~/.vouy/chatgpt-auth.json`,
`grok-auth.json`, `google-auth.json` (browser sign-ins). Keys never come back. Only `hint` (like `sk-…4f2a`) does.

Every answer that changes something also sends `{"news":"accounts"}` to your other phones.

### Shapes

Account row (`acct`):

```json
{"id":"anthropic","name":"Claude","icon":"claude","how":"key","status":"Your key","works":true,
 "hint":"sk-…4f2a","default":true,"own":false,"admin":false,"models":["claude-opus-5-5","claude-sonnet-5-6"]}
```

- `id`: the name in settings.json. Use it in every other op.
- `icon`: one of `claude chatgpt gemini grok copilot openrouter ollama own`.
- `how`: `signin` (browser sign-in), `key` (a key you pasted), `local` (a model server on this machine, no key), `admin` (a key your organization admin set; you can't change it here).
- `status`: short text for the right side of the row: `Signed in`, `Your key`, `On Office Mac mini`, `From your admin`, `Not reachable`, `Signed out`.
- `works`: true shows the green check. False means the row needs you (signed out, key gone, server down).
- `hint`: only for `key`, else null.
- `own`: true for "Your own" accounts (XOwn can edit them).

Add row (`offer`), for "Add another":

```json
{"id":"grok","name":"Grok","icon":"grok","how":"signin","flow":"paste","note":null}
```

- `flow`: `paste` (open the page, then paste the address it ends on), `code` (open the page and type the code shown; it finishes by itself), `key` (paste a key), `local` (nothing to type).
- `note`: a short line to show under the name, or null. Example for own: `Any address`.

### accounts.list

Request: `{}`

```json
{"accounts":[
  {"id":"anthropic","name":"Claude","icon":"claude","how":"key","status":"Your key","works":true,"hint":"sk-…4f2a","default":true,"own":false,"admin":false,"models":["claude-opus-5-5"]},
  {"id":"codex","name":"ChatGPT","icon":"chatgpt","how":"signin","status":"Signed in","works":true,"hint":null,"default":false,"own":false,"admin":false,"models":[]},
  {"id":"gemini","name":"Gemini","icon":"gemini","how":"key","status":"Your key","works":true,"hint":"AIza…9c1d","default":false,"own":false,"admin":false,"models":["gemini-3-pro"]},
  {"id":"ollama","name":"Ollama","icon":"ollama","how":"local","status":"On Office Mac mini","works":true,"hint":null,"default":false,"own":false,"admin":false,"models":["qwen-3-coder"]}
 ],
 "add":[
  {"id":"grok","name":"Grok","icon":"grok","how":"signin","flow":"paste","note":null},
  {"id":"copilot","name":"Copilot","icon":"copilot","how":"signin","flow":"code","note":null},
  {"id":"openrouter","name":"OpenRouter","icon":"openrouter","how":"signin","flow":"paste","note":"Or paste a key"},
  {"id":"","name":"Your own","icon":"own","how":"key","flow":"key","note":"Any address"}
 ],
 "fallback":"next","fallback_label":"Try the next one",
 "machine":"Office Mac mini"}
```

`fallback`: `next` or `stop`. With `next`, when the default account stops working (signed out, key removed, server gone), the server makes the next working account the default the next time accounts are read or changed. With `stop` it leaves the default alone and tasks fail with the reason.

### accounts.add_key

For `how: key` offers (anthropic, gemini, openrouter, openai, deepseek) and to replace a key.
Request: `{"account":"gemini","key":"AIza..."}`. Answer: `{"account": acct}`.
Errors: `The key has a space or special character in it. Copy it again.`

### accounts.signin

Starts a browser sign-in for `codex`, `grok`, `google`, `openrouter` or `copilot`.
Request: `{"account":"codex"}`

```json
{"flow":"f3a9c2","url":"https://auth.openai.com/oauth/authorize?...","code":null,"wait":"paste",
 "say":"Sign in on the page. It ends on a page that does not load. Copy its address and paste it here."}
```

For copilot: `{"flow":"7b1e04","url":"https://github.com/login/device","code":"WDJB-MJHT","wait":"auto","say":"Type this code on the page. This finishes by itself."}`

Open `url` in the phone's browser. Show `code` big when it is not null. A flow is forgotten after 10 minutes.

### accounts.signin_finish

Only for `wait: paste`. Request: `{"flow":"f3a9c2","address":"http://localhost:1455/auth/callback?code=...&state=..."}`
Answer: `{"account": acct}`. Errors: `That address is from another sign-in. Start again.`

### accounts.signin_state

Poll every 2 seconds for `wait: auto` (or listen for `{"news":"accounts"}`). Request: `{"flow":"7b1e04"}`
Answer: `{"state":"waiting"}`, `{"state":"done","account":acct}` or `{"state":"failed","error":"The code expired. Try again."}`.

### accounts.signin_cancel

Request: `{"flow":"7b1e04"}`. Answer: `{}`.

### accounts.remove

Request: `{"account":"gemini"}`. Answer: `{}`. Signs out of browser sign-ins, forgets the key, removes the provider.
Error for admin keys: `Your organization admin set this key. Ask them to change it.`

### accounts.fallback

Request: `{"mode":"next"}` or `{"mode":"stop"}`. Answer: `{"fallback":"next","fallback_label":"Try the next one"}`.

### accounts.own_get

For XOwn when editing. Request: `{"account":"office-models"}`

```json
{"id":"office-models","name":"Office models","url":"https://models.office.test/v1","kind":"openai","hint":"sk-…4f2a",
 "models":[{"id":"llama-4-70b","on":true},{"id":"qwen-3-coder","on":true}]}
```

`kind`: `openai` (OpenAI compatible chat), `anthropic`, `responses` (OpenAI Responses). Labels: OpenAI, Anthropic, Responses.

### accounts.own_probe

Asks the address which models it offers, before saving. Request: `{"url":"https://models.office.test/v1","key":"sk-...","kind":"openai","account":"office-models"}`
(`key` may be empty to use the saved one when `account` is given, but only for the address it was saved with.)
Answer: `{"models":["llama-4-70b","qwen-3-coder"]}`. Errors: `That address did not answer.`, `That address said the key is wrong.`,
`This is a new address, so type the key again.` Only `http://` and `https://` addresses are asked.

### accounts.own_save

Request:

```json
{"account":"","name":"Office models","url":"https://models.office.test/v1","key":"sk-...","kind":"openai",
 "models":[{"id":"llama-4-70b","on":true},{"id":"qwen-3-coder","on":true}]}
```

`account` empty makes a new one (its id comes from the name, like `office-models`). `key` empty keeps the saved key; `"key":null` with an existing account removes it.
A saved key is kept only while the address stays on the same host; a new host needs the key typed again
(`This is a new address, so type the key again.`), so a key never goes to an address it was not typed for.
Only accounts with `own: true` can be changed here; others answer `Only your own accounts can be changed here.`
A request never has its own `id` field: that name is the message id on the socket.
Answer: `{"account": acct}`.

### accounts.models

For the model picker (XModel). Request: `{}`

```json
{"models":[
  {"account":"anthropic","model":"claude-opus-5-5","name":"Opus 5.5","icon":"claude","sub":"Uses your key","efforts":["low","medium","high","xhigh","max"],"default":true},
  {"account":"codex","model":"","name":"ChatGPT","icon":"chatgpt","sub":"Signed in with ChatGPT","efforts":[],"default":false},
  {"account":"gemini","model":"gemini-3-pro","name":"Gemini 3 Pro","icon":"gemini","sub":"Uses your key","efforts":[],"default":false},
  {"account":"ollama","model":"qwen-3-coder","name":"Qwen 3 Coder","icon":"ollama","sub":"Runs on Office Mac mini","efforts":[],"default":false}
 ],
 "effort":"high","fast":false,
 "effort_labels":{"none":"None","minimal":"Minimal","low":"Low","medium":"Medium","high":"High","xhigh":"Extra","max":"Max","ultra":"Ultra"}}
```

`model: ""` means the account's own usual model. Exactly one row has `default: true`: the model new tasks use. Local models are asked from the model server each time (cut at 500 rows).
`efforts` are in order, lowest first. Empty means the model has no effort choice.

### accounts.default

Makes a model the default for new tasks, on phone, desktop and terminal alike.
Request: `{"account":"anthropic","model":"claude-opus-5-5","effort":"high","fast":false}` (`effort` and `fast` may be left out).
Answer: the same as `accounts.models`.

To change the model of one running task, use the task's own options (`option` op), not this.

### Who may do what

Accounts are shared by everyone on the server. In an organization, members may use `list`, `models` and the
sign-in state; every op that changes something needs an admin, else: `Only an admin can change AI accounts.`
A phone linked with the server's own link counts as the owner. Ops not listed here answer
`This server is older or newer than your app. Update both.`

Every change to settings.json keeps a copy in `~/.vouy/backups` first, as the desktop does; only the newest 30 copies are kept.

## prefs: how Vouy works

Screen: XRuntime. Read and set in the files the engine and the desktop app use:
`~/.vouy/settings.json` (the engine: `permission_mode`, `effort`,
`auto_compact_percent`) and the desktop's `prefs` table in `~/.vouy/vouy.db`
(`max_concurrent_agents`, `persistent_mode`, `agent_team`, `computer_use`,
`image_model`, `audio_model`). Unknown keys in both stay as they are.

Who reads what: the engine reads its three on every task, from the phone too. The
server adds the keep-going words to every task it starts from a phone while
`persistent_mode` is on. `max_concurrent_agents`, `agent_team`, `computer_use`,
`image_model` and `audio_model` are read only by the desktop app on that computer:
they change what the desktop app does there, not tasks started from the phone.

Organizations: every member can read; only an admin can set
(`{"error": "Only an admin can change this."}`).

#### prefs.get
Ask: `{}`.
```json
{"can_set": true,
 "ask_before": "ask",
 "ask_before_title": "Commands and pushes",
 "ask_before_choices": [
  {"id": "ask", "title": "Commands and pushes", "about": "Asks before it runs a command, pushes or changes files outside the project"},
  {"id": "auto", "title": "Only risky steps", "about": "A second model checks each step and asks you only about risky ones"},
  {"id": "full-access", "title": "Nothing", "about": "Never asks"}
 ],
 "effort": "high", "effort_title": "High",
 "effort_choices": [{"id": "auto", "title": "Auto"}, {"id": "low", "title": "Low"}, {"id": "medium", "title": "Medium"}, {"id": "high", "title": "High"}, {"id": "xhigh", "title": "Extra high"}, {"id": "max", "title": "Max"}],
 "helpers": 4, "helpers_choices": [4, 8, 16, 32, 50],
 "keep_going": true,
 "shorten": true, "shorten_at": 65, "shorten_choices": [45, 65, 80],
 "several": false,
 "computer": true,
 "picture": "openai/gpt-image-1", "picture_title": "GPT Image",
 "picture_choices": [{"id": "openai/gpt-image-1", "title": "GPT Image"}, {"id": "openai/dall-e-3", "title": "DALL-E 3"}, {"id": "openrouter/black-forest-labs/flux.2-pro", "title": "Flux 2 Pro"}],
 "speech": "local/kokoro", "speech_title": "On Office Mac mini",
 "speech_choices": [{"id": "local/kokoro", "title": "On Office Mac mini"}, {"id": "openai/tts-1", "title": "OpenAI"}]}
```
- `ask_before`: what Vouy asks before. `effort`: the usual effort ("auto" when none is set).
  It can be a name the model supports that isn't in `effort_choices` (set in the
  terminal, such as "minimal"); `effort_title` then shows it in words ("Minimal").
- `helpers`: helpers at once. The desktop reads it, and the server also uses it
  as the most Crew and Flock workers it runs side by side for one person.
  `keep_going`: keep going until it's done.
- `shorten_at`: "When a chat is 65% full". Vouy always shortens long chats, so
  `shorten` is always true; only the percent can change.
- `several`: ask several models (combines the best of each answer). Phone tasks
  get the `team_ask` tool only while it is on (see [tools](#tools-what-a-phone-task-can-use)).
- `computer`: use the mouse and keyboard.
- `picture`, `speech`: the models for pictures and speech. "On <server name>"
  means it runs on this server; the name is the same as `machine.info` `name`
  ("On this server" when there is none). Phone tasks use them in `media_generate`.

#### prefs.set
Ask: `{"key": "effort", "value": "medium"}`. Keys and values:
`ask_before` (a choice id), `effort` (a choice id), `helpers` (one of the
choices), `keep_going` (bool), `shorten_at` (10 to 80), `several` (bool),
`computer` (bool), `picture` (a choice id), `speech` (a choice id).
`shorten: false` answers `{"error": "Vouy always shortens long chats. You can choose when."}`.
Answer: the whole `prefs.get` answer, changed.

## usage: tokens and cost

Screen: XUsage. Counted the way the desktop app counts (`app/src/usage.rs`):
every `model_call` of purpose `turn` in `~/.vouy/sessions/v2/*/log.jsonl`,
failed calls left out, cost from the call's `cost_usd` or else the same price
table (cached input at a tenth), local and `:free` models cost nothing.

Organizations: only an admin sees usage, since it covers every member's tasks.
A member gets `{"error": "Only an admin can see what this server used."}`.

#### usage.get
Ask: `{"range": "7d", "tz": -480}`. `range`: `"7d"`, `"30d"` or `"all"`. `tz`: the
phone's offset from UTC in minutes (Los Angeles in winter is -480), so days
start at the phone's midnight. Default 0.

```json
{"range": "7d", "tokens": 4200000, "input": 3900000, "output": 300000, "cost": 11.8, "calls": 412, "tasks": 23,
 "days": [
  {"day": 1766649600, "tokens": 520000, "cost": 1.4},
  {"day": 1766736000, "tokens": 90000, "cost": 0.2},
  {"day": 1766822400, "tokens": 260000, "cost": 0.7},
  {"day": 1766908800, "tokens": 820000, "cost": 2.3},
  {"day": 1766995200, "tokens": 1200000, "cost": 3.4},
  {"day": 1767081600, "tokens": 1000000, "cost": 2.6},
  {"day": 1767168000, "tokens": 820000, "cost": 2.2}
 ],
 "top": 4,
 "models": [
  {"model": "claude-opus-5-5", "title": "Opus 5.5", "provider": "anthropic", "tokens": 2900000, "cost": 9.1, "free": false},
  {"model": "gpt-6", "title": "GPT-6", "provider": "openai", "tokens": 1000000, "cost": 2.7, "free": false},
  {"model": "qwen3-coder", "title": "Qwen 3 Coder", "provider": "ollama", "tokens": 300000, "cost": 0, "free": true}
 ],
 "cut": false}
```
- `tokens` is input plus output. `cost` is in US dollars ("About $11.80 at pay-as-you-go prices").
- `days`: one row per day, oldest first, `day` is the unix second of that
  day's midnight in the phone's time zone. 7 rows for 7d, 30 for 30d. For
  `all`, one row per day from the first day with use to today, at most 500
  (the oldest are dropped and `cut` is true).
- `top`: index into `days` of the busiest day (the one to label "1.2 M").
- `models`: biggest first, one row per provider and model (the same model from two
  providers is two rows, as on the desktop). `free`: a local or free model ("Free").
- Logs that haven't changed since before the range starts are skipped, so 7d stays quick.

`usage.get` also has `projects`: tokens and cost by project, biggest first (Usage, "Projects").
```json
"projects": [
  {"project": "aurora", "tokens": 2600000, "cost": 7.4},
  {"project": "site", "tokens": 1000000, "cost": 2.8}
]
```
The project is the task's folder name in the work folder (from `~/.vouy/sessions/v2/index.jsonl`),
or the folder's last name when the task ran elsewhere. Calls from tasks the index doesn't know
count in the totals but in no project.

#### usage.limits
Ask: `{}`. Plan limits and when they start over, as the engine reports them for the account
it is signed in with (`vouy usage --json`). Usage, "Limits".
```json
{"items": [
  {"title": "ChatGPT", "icon": "openai", "used": 0.62, "window": "5-hour window", "resets": 1798740000},
  {"title": "ChatGPT", "icon": "openai", "used": 0.18, "window": "7-day window", "resets": 1799100000},
  {"title": "Grok", "icon": "grok", "used": 0.43, "window": "This week", "resets": 1799020800},
  {"title": "AI Gateway budget", "icon": "vercel", "used": 0.25, "window": "This month", "resets": 1798761600}
 ]}
```
- `used` is 0 to 1. `resets`: unix seconds, null when not reported.
- Rows come only from what the provider really reports: a ChatGPT plan (Codex) its limit
  windows, Grok its allowance, AI Gateway its budget. API keys and other providers report no
  limits, so `items` is empty and the phone shows no Limits part. Also empty when the engine
  can't reach the provider right now.
- Organizations: admin only, like `usage.get`.

## imports: bring chats from other coding tools

Screen: XImport. Reads the other tools' files in the server's home folder (the engine's home), the same way the
desktop app does (`app/src/import.rs`), and writes Vouy sessions to `~/.vouy/sessions/v2`. The originals are not changed.
Bringing a chat twice does not make a copy: it is skipped. A chat keeps its folder when that folder is in the server's
work folder; otherwise it goes to the project with the same name, or else to the work folder itself, so the phone can open it. `imports.bring` needs an admin in an organization, since everyone sees the chats.

### imports.scan

Request: `{}`

```json
{"machine":"Office Mac mini",
 "tools":[
  {"id":"claude","name":"Claude Code","chats":131,"projects":9,"new":131,"on":true},
  {"id":"codex","name":"Codex","chats":58,"projects":4,"new":58,"on":true},
  {"id":"cursor","name":"Cursor","chats":0,"projects":23,"new":0,"on":true},
  {"id":"opencode","name":"OpenCode","chats":12,"projects":2,"new":12,"on":false},
  {"id":"gemini","name":"Gemini CLI","chats":9,"projects":0,"new":9,"on":false}
 ],
 "none":["Aider"],
 "running":false}
```

- `tools`: only tools where something was found. `chats` is how many conversations were found, `new` how many are not brought yet.
- `on`: a suggestion for the switch (true when there is something new). The phone keeps its own switches.
- Cursor keeps its chats in a database Vouy can't read, so it brings only the project folders (`projects`). Show "23 projects".
- `none`: names of tools with nothing found, for the line "No chats found in Aider."
- At most 200 chats per tool are read, as on the desktop.

### imports.bring

Request: `{"tools":["claude","codex","cursor"]}`. Takes a while; it answers when done.

```json
{"brought":212,"skipped":0,"projects":13}
```

Error when another bring is running: `Chats are already being brought. Wait for that to finish.`

### imports.progress

Ask every second while `imports.bring` runs (it is fine to send both at once on the socket).
Request: `{}`

```json
{"running":true,"tool":"Codex","done":140,"total":212}
```

When nothing runs: `{"running":false,"tool":null,"done":0,"total":0}`.

### imports.pick

The switches are kept on the server, so a phone that leaves in the middle (or another phone)
finds the same picks. Request: `{"tool":"codex","on":false}`. Answer: `{"tool":"codex","on":false}`.
Admin only in an organization, like `imports.bring`.

- Kept in `~/.vouy/phone-import-picks.json` of the server's home.
- Two phones switching at the same time both keep their switch (the file is changed under a lock).
- `imports.scan` then gives the saved pick as `on`, and `"picked": true` on that tool
  (`"picked": false` when `on` is only the suggestion).
- `imports.bring` saves its `tools` as the picks too, before it starts.

## team: your organization and yourself

Screens: XTeamAdmin, XProfile. These ops run inside the server (they read the organization through `org.rs`).
Changes reach every phone of the organization as `{"news":"team"}`.

### team.get

Request: `{}`

```json
{"org":true,"name":"Woodlands studio","me":"mem_k2a9","admin":true,
 "members":[
  {"id":"mem_k2a9","name":"Sam","email":"sam@example.com","initial":"S","color":"#2F5293","role":"admin","state":"active","you":true,"label":"You, admin","last_seen":1798709400},
  {"id":"mem_p1x7","name":"Noor","email":"noor@example.com","initial":"N","color":"#7E3F63","role":"member","state":"active","you":false,"label":"Member","last_seen":1798705000},
  {"id":"mem_q8c3","name":"Ines","email":"ines@example.com","initial":"I","color":"#3F6B4A","role":"member","state":"invited","you":false,"label":"Invited","last_seen":0},
  {"id":"mem_t4b0","name":"Theo","email":"theo@example.com","initial":"T","color":"#7D5A2A","role":"member","state":"off","you":false,"label":"Turned off","last_seen":1798000000}
 ],
 "seats":10,"used":4,"left":6,
 "features":[
  {"id":"mobile","name":"The phone app","on":true},
  {"id":"crew","name":"Crew","on":true},
  {"id":"flock","name":"Flock","on":false},
  {"id":"tides","name":"Tides","on":true}
 ]}
```

- `state`: `active`, `invited` (never signed in yet), `off` (turned off by an admin). `label` is ready to show on the right of the row.
- Without an organization (a server used by one person through its link), `org` is false, `members` is empty and `name` is the server's name. Hide the team screen then.
- Members who are not admins get the same answer, but every change below fails with `Only an admin can change the team.`

### team.invite

Request: `{"email":"ines@example.com","name":"Ines","role":"member"}` (`name` and `role` may be left out).
Answer: `{"member": row, "left":5}`. They join by signing in with Google at the server's address with that email.
Errors: `Enter a valid email address.`, `A member with this email already exists.`, `All 10 seats are taken.`

### team.member

Request: `{"member":"mem_p1x7","role":"admin"}` and/or `{"member":"mem_p1x7","on":false}`.
Answer: `{"member": row}`. Turning someone off signs them out of every app at once.
Errors: `You can't turn off or demote the last admin.`

### team.remove

Request: `{"member":"mem_t4b0"}`. Answer: `{"left":7}`. Errors: `You can't remove the last admin.`

### team.features

Request: `{"mobile":true,"crew":true,"flock":false,"tides":true}` (any subset). Answer: `{"features":[...]}` as in `team.get`.
Turning the phone app off cuts every member's phone at once (admins too). The owner's linked phone keeps working.
With Crew, Flock or Tides off, every `crew.*`, `flock.*` or `tides.*` op from a member who is not an admin answers
`Your admin turned off Flock for members.` (with the feature's name). Admins and the owner's phone keep them.

### team.me

For XProfile. Request: `{}`

```json
{"name":"Sam","initial":"S","color":"#2F5293","picture":null,"does":"Developer","use_name":true,
 "team":"Woodlands studio","role":"admin","role_label":"Admin","signin":"Signed in with Google"}
```

- `picture`: a `data:image/jpeg;base64,...` string when one was set, else null (show the letter on `color`).
- Without an organization `team`, `role` and `role_label` are null (show no team row) and `signin` is `Linked with this server's code`. `name` is `You` until one is set; `does` is then `""`.

### team.me_set

Request: any of `{"name":"Sam","does":"Developer","use_name":true,"picture":"data:image/jpeg;base64,..."}`.
`"picture":null` removes it. Pictures up to 1 MB, JPEG or PNG. Answer: the same as `team.me`.
With `use_name` on, new tasks are told your name and what you do, so replies can use them.
In an organization your name also changes for the admin.

### team.leave

A member leaves the team from their own phone (XTeamAdmin, your own row). Request: `{}`. Answer: `{"left":true}`.
They are signed out of every app about a second later, and their phones get no more notifications from this server.
Their tasks, crew and memories stay on the server; nobody else can open their tasks from a phone. To remove them, use `team.forget` first.
Errors: `You're the last admin. Make someone else an admin first.`, and for the server's own phone (it is not a member)
`This server is yours, so you can't leave it. Remove it from this phone instead.`

### team.forget

Deletes everything this server keeps for the person who asks (Privacy and security, Delete). Request: `{}`.
Answer: `{"tasks":4,"memories":0,"phones":1,"work_stays":false}`.

- Their open tasks are closed, then every task they own goes: its log, its line in the task list, pins and archive marks, Undo records, inbox and history lines.
- In an organization: their own crew, flock and tides folder, their profile and picture, their pet setting and their phones' notification sign-ups.
- For the server's own phone (`work_stays` true): every task that is not a member's, including ones from the desktop app, the server's crew, flock and tides, every memory, the profile and the notification sign-ups.
  Files in the work folder stay, and so do the server's settings, AI accounts and members' data.
- Files anyone attached from a phone live in the project's `.vouy/uploads` folder in the work folder; they stay too and are swept after 30 days.
- Membership stays: call `team.leave` after it to leave too. Nothing of another member is changed.

## texts: send Vouy a task from another app

Screen: XText. Changing anything needs an admin (or the owner's linked phone): `Only an admin can change this.`
Telegram runs on the server itself. iMessage and email are desktop-only, and the server says why.
Settings are in `~/.vouy/telegram.json`, the same file the desktop app uses (extra fields are kept).

### texts.get

Request: `{}`

```json
{"bridges":[
  {"id":"telegram","name":"Telegram","on":true,"ready":true,"sub":"Only you can use the bot","why":null,"bot":"aurora_vouy_bot","senders":1,"code":null,"error":null},
  {"id":"imessage","name":"iMessage","on":false,"ready":false,"sub":"Needs a Mac that stays on","why":"iMessage works only in the Vouy app on a Mac. This server can't use it.","bot":null,"senders":0,"code":null,"error":null},
  {"id":"email","name":"Email","on":false,"ready":false,"sub":"Needs the Vouy app on a Mac","why":"Vouy can email you from the app on a Mac, but it can't take tasks by email yet.","bot":null,"senders":0,"code":null,"error":null}
 ],
 "may":{"any_model":true,"files":true,"commands":"checked","commands_label":"After a yes"},
 "projects":["aurora","site"],"project":"aurora"}
```

- `ready`: false means the switch can't be turned on here. Show `why` when the row is tapped.
- `sub`: the line under the name.
- `code`: while waiting for you to pair, a 6 digit code. Show: "Send /start 482913 to @aurora_vouy_bot."
- `error`: the last problem the bot had, like `Telegram turned down the token.`, else null.
- `senders`: how many Telegram accounts may use the bot.

`may.commands`: `never`, `checked` or `always`. Labels: Never, After a yes, Always.
- `never`: nothing changes without a yes, and a text can't give one, so the task only reads.
- `checked`: Vouy's safety check must say yes to each command (the engine's auto mode).
- `always`: commands run without asking.
With `files` off, the task can't change files or run commands, whatever `commands` says.
`any_model` off keeps every text on the default model; on, `/model ID` in a text switches.

Messages: plain text starts a task in the current project and the reply comes back in the chat. Tasks run one at a time;
a text sent while one runs waits its turn and the bot says `Got it. I'll start once the task before it is done.`
(at most 8 wait; more get `I have too many tasks waiting. Send this again when I reply.`). `@aurora fix the tests` picks a project. `/projects`, `/use NAME`, `/status`, `/models`, `/model ID`, `/help` also work.

### texts.telegram_on

Request: `{"token":"123456:ABC..."}` (token may be left out to turn the saved bot back on).
Checks the token with Telegram and turns the bot on. If nobody may use it yet, the answer has a pairing `code`:

```json
{"bot":"aurora_vouy_bot","code":"482913"}
```

The first Telegram account that sends `/start 482913` to the bot becomes its sender. The phone gets `{"news":"texts"}` when that happens.
A Telegram account that sends five wrong codes is ignored until the bot restarts or gets a new token.
Only one program may poll a bot: if the desktop app on the same home already runs it, `error` reads
`This bot is already running in another Vouy app. Stop it there first.`
Errors: `Telegram turned down this token. Copy it again from @BotFather.`

### texts.telegram_off

Request: `{}`. Answer: `{}`. Stops the bot. The token stays saved.

### texts.pair

Makes a new pairing code, to let one more Telegram account in. Request: `{}`. Answer: `{"code":"118204"}`.

### texts.senders_clear

Request: `{}`. Answer: `{}`. Nobody may use the bot until you pair again.

### texts.may

Request: any of `{"any_model":true,"files":true,"commands":"checked"}`. Answer: the `may` object.

### texts.use

Picks the project new texts start in. Request: `{"project":"aurora"}`. Answer: `{"project":"aurora"}`.

### imessage, email

`texts.imessage_on` and `texts.email_on` answer with the error in `why`.

## push: notifications on the phone

Screens: XAlerts, XLock. The server keeps each phone's push address and choices in its data folder
(`push.json`, readable only by the server). It never sends to Apple itself: Apple's key can't be inside a server
that other people host. It encrypts the message for the phone and posts it to a relay (`VOUY_PUSH_RELAY`), which
adds Apple's signature and forwards it. The relay only sees the phone's push token and encrypted text.

### Encryption (for VouyNotify)

The phone makes an X25519 key pair and sends the public key. For each message the server makes a new key pair, and:
- `secret = X25519(server_private, phone_public)`
- `key = HKDF-SHA256(salt = server_public || phone_public, ikm = secret, info = "vouy push v1")`, 32 bytes
- `box = AES-256-GCM(key, nonce = 12 random bytes, plaintext = JSON)`
- APNs payload: `{"aps":{"alert":{"title":"Vouy","body":"Vouy needs you"},"mutable-content":1,"sound":"chime.caf","category":"ASK"},"v":1,"epk":"<b64 server_public>","n":"<b64 nonce>","box":"<b64 ciphertext+tag>"}` (standard base64)
- The fallback alert (when the extension can't decrypt) is always plain: `Vouy needs you`, `A task is done`, `A task failed`.

Plaintext JSON, ready to show:

```json
{"kind":"ask","title":"Release 0.4.2 needs you","body":"Run git push origin main?","session":"s_81fa","run":"9c0e1a22b7d4f310",
 "cwd":"/work/aurora","project":"aurora","ask":"hub-17","options":[{"id":"allow_once","name":"Allow","kind":"allow_once"},{"id":"reject_once","name":"Don't allow","kind":"reject_once"}],
 "cut":false,"at":1798709460,"server":"office-7f3a"}
```

- `server`: the phone's own id for the server this came from, as the phone gave it in `push.register` (null if it gave none). Every message has it, also with "Hide details" on, so a tapped notification opens the right server.

- `kind`: `ask`, `done`, `failed`, `tide`.
- `body` for a phone task's tool says what the tool will do, like the approval card: "Make this picture: a red fox?", "Write this document: notes/plan.md?".
- `cut`: true when the command was shortened. Then show no Allow button, only Open (plan section 7).
- With "Hide details" on, the plaintext is only `{"kind":"ask","title":"Vouy needs you","body":"","at":...,"server":"office-7f3a"}` (whatever the kind) and has no task fields,
  and the `ASK` category is left out, so the notification has no Allow buttons (it opens the app instead).
  The Live Activity then holds only `{"title":null,"state":"working","since":...,"doing":null,"server":...}`: no title, words or project, sealed or not, so the Lock Screen shows "Vouy".
- To answer from the Lock Screen, open the hub, `open` the session with `run`, then `answer` with `ask` and the option id.

Live Activity (Progress on the Lock Screen): the phone may also send an ActivityKit push token per task. Updates go with
APNs push type `liveactivity`, `{"aps":{"timestamp":..,"event":"update","content-state":{"v":1,"epk":..,"n":..,"box":..}}}`,
where `box` holds `{"title":"Save button","state":"working","since":1798709376,"doing":"Editing card.rs","server":"office-7f3a"}`; `event` is `end` when the turn ends.
`since` is when the turn started. `doing` is what the task does right now (the hub row's `doing`), or null. An update is sent when
the task's state changes (`working`, `waiting`, `idle`, `failed`), and while it works when `doing` changes, at most every 15 seconds.

### push.get

Request: `{"device":"<this phone's id>"}`

```json
{"relay":true,"why":null,"registered":true,
 "alerts":{"ask":true,"done":true,"failed":true,"tides":"problems","progress":true,"hide":false,
  "sound":"chime","quiet":{"on":true,"from":1320,"to":420}},
 "tides_labels":{"all":"Everything","problems":"Only problems","off":"Off"},
 "sounds":[{"id":"chime","name":"Vouy chime"},{"id":"default","name":"Phone default"},{"id":"none","name":"None"}]}
```

- `relay` false means no relay is set on this server; `why` then reads `Notifications are off on this server. Its owner can set VOUY_PUSH_RELAY.` Every other op still saves choices.
- `quiet.from` and `quiet.to` are minutes after midnight in the phone's time zone (1320 is 22:00, 420 is 7:00).

### push.register

Sent at launch and whenever the token changes.
Request:

```json
{"device":"<stable id the phone makes>","token":"<APNs device token, hex>","key":"<b64 X25519 public key, 32 bytes>",
 "env":"production","topic":"uy.vo.mobile","tz":60,"name":"Sam's iPhone","server":"office-7f3a"}
```

`env`: `production` or `sandbox`. `tz`: the phone's offset from UTC in minutes now (send again when it changes).
`server`: the phone's own id for this server (letters, digits, `-`, `_`, `.`, at most 64); it comes back in every message.
Answer: the same as `push.get`. A phone can hold one entry per server person; registering again replaces it.

### push.set

Request: `{"device":"...","alerts":{...any of the fields above...}}`. Answer: the same as `push.get`.

### push.activity

Request: `{"device":"...","session":"a0eX","token":"<ActivityKit push token, hex>"}`. `"token":null` stops it. Answer: `{}`.

### push.forget

Request: `{"device":"..."}`. Answer: `{}`. The server stops sending to this phone.

### push.test

Request: `{"device":"..."}`. Sends a `done` message titled "Notifications work" now, ignoring quiet hours.
Answer: `{"sent":true}`. Errors: `Notifications are off on this server. Its owner can set VOUY_PUSH_RELAY.`, `The relay did not take it: <reason>.`

### When the server sends

- A task asks for a yes (`ask`), finishes (`done`) or fails (`failed`), and nobody is looking at that task on a phone at that moment.
- Only to the person who owns the task, and only for the kinds they turned on.
- Quiet hours: `done`, `failed` and `tide` wait (they are dropped, not saved); `ask` still comes, without sound.
- Tides: `problems` sends only failed tide runs, `all` sends all, `off` none. The server learns of a finished run from the
  tides area's own news, `{"news":"tides","done":{"name":...,"ok":...}}` (see tides.md), so tides needs no other hook.
- At most one `done` or `failed` message per task every 5 seconds, and at most 60 messages a minute per server.
  An `ask` is never held back by the 5 second rule: a task waits for the answer, so asks can't pile up, and a second
  ask right after the first still reaches the phone.

### The relay (mobile/relay)

`POST {VOUY_PUSH_RELAY}/push` with JSON
`{"token":"<hex>","env":"production","topic":"uy.vo.mobile","type":"alert"|"liveactivity","priority":10,"payload":{...}}`.
Answer `{"ok":true}` or `{"ok":false,"error":"..."}` with status 400, 410 (token no longer valid: the server forgets the phone), 429 or 502.

The relay refuses any payload that could carry readable text: an alert may hold only `aps` (title and body of at most
60 characters, like "Vouy needs you") and the sealed `v`, `epk`, `n`, `box`; a Live Activity update only a sealed
`content-state`. It signs with the owner's Apple key (ES256), forwards with HTTP/2 and keeps nothing.
See `mobile/relay/README.md`.

## machine: this server (live)

Screens: XServers (and XSettings rows that point to it). The phone keeps its
own list of servers; these ops are about the one it is talking to.

Organizations: every member sees `machine.info` and `machine.ping`. Only an
admin can update, see every device, or remove one. A member sees only their own
connections in `machine.devices`.

#### machine.info
Ask: `{}`, or `{"check": true}` from the Runtime screen.
```json
{"name": "Office Mac mini", "address": "office.example.com:7332",
 "version": "0.1.51", "server": "0.1.51", "engine": "0.1.51",
 "latest": "0.1.52", "update_ready": true,
 "can_update": false, "how": "This server runs in Docker, so pull the new image and start it again: docker compose pull, then docker compose up -d.",
 "devices": 3, "online": 2, "admin": true, "now": 1767200460}
```
- `name`: `VOUY_NAME`, else the computer's name (not a Docker container id), else
  the host from `VOUY_HOST` when it is a name rather than an address, else "Vouy server".
- `version`: the Vouy version to show ("Vouy 0.1.51"): the engine's. `server`: this server program's.
- `latest`: the newest Vouy the server knows of, or null when it has not learned it yet.
  The server asks vo.uy in the background, never while an answer waits: about a minute after it
  starts, then once a day, and when a phone sends `check` (at most every 10 minutes, or again
  when the last try failed). It says nothing when it is offline. When the answer brings a new
  version, the phone that asked gets `{"news":"machine"}`. `update_ready`: `latest` is newer than `version`.
- `can_update`: `machine.update` really works here. When false, `how` says in
  one sentence how to update instead. Null when `can_update` is true.
- `devices`: phones and computers known ("Phones and computers 3"). `online`: connected now.

#### machine.devices
Ask: `{}`.
```json
{"items": [
  {"id": "Qm9fZ3Jq3k2s", "name": "Sam's iPhone", "kind": "phone", "since": 1764000000, "online": true, "last": 1767200400, "me": true, "can_remove": true},
  {"id": "aX2b9c1LmQwe", "name": "Sam's MacBook", "kind": "computer", "since": 1763000000, "online": true, "last": 1767200300, "me": false, "can_remove": true},
  {"id": "member:mem_8f2k", "name": "lee@studio.io", "kind": "member", "since": null, "online": true, "last": 1767200100, "me": false, "can_remove": false}
 ]}
```
`kind`: `phone`, `computer` (paired by a link) or `member` (an organization
member signed in with Google; remove them in Team). `last`: when it was last
connected (null when never seen since the server started). `me`: the device asking.

#### machine.remove
Ask: `{"device": "aX2b9c1LmQwe"}` (the `id` from `machine.devices`). Answer: `{"removed": "Sam's MacBook"}`. It is cut off at once.
Removing yourself works too and closes your connection.

#### machine.leave
For a phone that removes this server from its own list (Settings, Servers, Remove; Cancel on the connect page; Erase everything). Any member may send it.
Ask: `{"device": "<this phone's push id>"}` (`device` optional). Answer: `{"left": true, "key": true, "push": true}`.
- It forgets only the phone asking: its own key (`key` true when one was removed; a member signed in with Google has none) and the push registration of `device` (`push` true when one was removed). Nothing else changes, tasks stay.
- The connection is closed a second later. Adding the server again needs a new link.

#### machine.ping
Ask: `{}`. Answer: `{"at": 1767200460123}` (server time in milliseconds). The phone
times the round trip itself ("Connected, 12 ms").

#### machine.update
Ask: `{}`. Updates the engine with `vouy upgrade`. Answer:
`{"from": "0.1.51", "to": "0.1.52", "status": "upgraded"}` (`status` is `"up_to_date"` when there was nothing new).
Where it can't, the answer is the error from `how`. Tasks that are running
keep the old version until they start again.

#### machine.programs
Ask: `{}`. Programs that your Vouy tasks started and that still run, such as a dev
server a task left running in the background (Runtime, "Programs").
```json
{"items": [
  {"pid": 4121, "command": "npm run dev", "since": 1798708920, "ports": [3000], "url": "localhost:3000", "project": "aurora", "title": "Save button"}
 ]}
```
- Found two ways: children of the engines of your open tasks whose folder is the task's folder, and (on Linux)
  any program that carries a task's `VOUY_SESSION_ID`, also after its task closed.
- `command` is the program itself, not the shell around it. `since`: unix seconds it started.
  `ports`: ports it or its children listen on (`url` is the first one). `project`: the task's
  project. `title`: the task's title, null when unknown. At most 500 rows.
- Organizations: a member sees only programs from their own tasks; an admin sees all.

#### machine.program_stop
Ask: `{"pid": 4121}`. Answer: `{"stopped": true}`. Stops the program and everything it started.
A program that ignores the stop is ended for good after 3 seconds; when it still runs after that, the
answer is `That program couldn't be stopped.` Only a pid from your own `machine.programs` list; anything else is
`That program isn't running anymore, or it isn't one of yours.`

#### machine.logs
Ask: `{"pid": 4121}` for a program, or `{"server": true}` for the server's own log.
```json
{"text": "Serving HTTP on 127.0.0.1 port 3000 (http://127.0.0.1:3000/) ...\n127.0.0.1 - - [31/Dec/2026 09:40:55] \"GET / HTTP/1.1\" 200 -", "cut": true}
```
- A program's log is what it printed, read from the engine's capture of the command (or from
  the file it writes to, when that file is in the work folder). `text` is the last 200 lines,
  `cut` is true when there was more. Empty `text` when it printed nothing yet or
  the log can't be read on this computer (only Linux keeps it readable).
- The server's log: what the server printed since it started (who connected, who was refused),
  each line with the time, last 200 lines. Only an admin can read it.
- Keys, tokens, pairing links and anything that looks like one are replaced with `[hidden]` in both.
  After a name like `password:`, `api_key=`, `"token":`, `--password` or `Authorization:` the rest
  of the line is hidden, and so is a password inside a link (`https://[hidden]@example.com`).

## Ops only the server sends

The server runs some ops of its own in a short-lived helper. A phone that sends one gets "This server is older or newer than your app. Update both."
They are `accounts.row`, `accounts.save_signin`, `crew.post`, `crew.prompt`, `crew.reply`, `crew.task_next`, `crew.task_done`,
`crew.task_halt`, `crew.task_resume`, `git.describe`, `knows.expand`, `git.mark_begin`, `git.mark_end`, `git.told`, `git.turns`,
`sessions.forget`, `sessions.wipe`, `texts.paired`, `texts.bot_error`, `tides.begin`, `tides.due`, `tides.finish`, `tides.settle`, `tides.touch`.
