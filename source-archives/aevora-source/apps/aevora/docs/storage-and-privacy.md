# Storage and privacy

## Privacy in short

- No account, no telemetry, no crash reports, no update check. The app opens no network connection by itself.
- A web link opens in the browser when a person clicks it. Cards for web links show the title and address that were typed or pasted; nothing is fetched.
- Agents reach nothing until a person switches them on. What they can do then is in [the integration document](integration.md).
- Files are not encrypted. Anyone who can read the folder can read the content. Use the encryption of the disk for that.

## Where things are

The **workspace** is one folder, `~/Documents/Aevora` when `~/Documents` exists and `~/Aevora` otherwise. It can be any folder. Settings are kept apart from it, in the config folder of the system (`~/.config/aevora` on Linux).

| Path in the workspace | What it is |
| --- | --- |
| `workspace.json` | Marks the folder as a workspace and holds the format version |
| `notes/*.md`, `documents/**/*.md` | One Markdown file per page, with a small front matter for id, tags and project |
| `attachments/` | Images and files that pages and canvases use |
| `tasks.json`, `projects.json`, `calendar.json` | Lists with a format name and a version |
| `canvases/<id>/canvas.json` | The last full snapshot of a canvas |
| `canvases/<id>/journal.log` | Every change since the snapshot, one line with a checksum per step |
| `canvases/<id>/summary.json` | Title, counts and age for the gallery. Can be rebuilt. |
| `canvases/<id>/agent-history.json` | What agents changed, so that it can be shown and taken back |
| `.aevora/trash/` | What was deleted, for 30 days. Things deleted together share one `.json` file. A page or canvas lies beside it as an `.item`. |
| `.aevora/history/` | Earlier versions of pages, one file for each page. See below. |
| `.aevora/backups/last`, `daily`, `damaged` | For the three lists: the version before the last save, one copy a day for 7 days, and damaged files as they were found |
| `.aevora/state.json` | Tabs, favorites, saved views, the running timer, zoom of canvases and other things that only matter to the window |
| `.aevora/lock` | Keeps two windows from writing to one workspace |
| `.aevora/agents/` | Who has access, without the secrets, what agents did, answers for calls that are sent again, and the texts of pages that agents replaced |
| `.aevora/endpoint.json` | How the command for agents finds the open window |

Two variables move everything, which is useful for tests and portable use: `AEVORA_WORKSPACE` and `AEVORA_CONFIG_DIR`.

New files are readable only by the person who owns them (mode 600, folders 700) on Linux and macOS. On Windows they follow the rights of their folder. Only the two kinds of files with a key in them, `.aevora/endpoint.json` and the secrets of agents, are closed to other people there.

## How a save works

1. Changes are saved 0.6 seconds after the last one, and when the window closes. A thread does the writing, so typing never waits for the disk.
2. A file is written next to its target under another name, flushed to the disk and then moved over the old one. A crash leaves the old or the new version, never half of one.
3. Before a page, a list or a canvas is changed on the disk, the app checks that it is still the one it read. If another program changed it, that version is kept too: a page or a list beside the file as "Title (changed elsewhere)", a canvas as one of its own with that title. The person is told.
4. A canvas appends its change to the journal. At 1 MB, and when the canvas closes, a new snapshot is written and the journal starts again. The snapshot and the journal before are kept.
5. What is deleted is written to the trash first and leaves its list after that. What comes back is written to the list first and leaves the trash after that. After a crash in between it is in one of the two places, or in both when it was changed just before. It is never in none.
6. If a save fails, the change stays in memory, the bar says so with the reason, and the app tries again every 8 seconds. Closing the window asks first.

## How damage is handled

- A list that cannot be read is copied to `backups/damaged`, and the newest good backup is used. An entry that cannot be read stays in the file as it is, and the rest is loaded.
- A journal that ends in the middle of a line loses only that step. The cut-off part is kept in a file next to the journal.
- A snapshot that cannot be read is rebuilt from the one before and both journals, and written again at once.
- A damaged list never replaces a good backup.
- Temporary files that a crash left behind are removed at the next start.
- A list from a newer version is opened for reading only. A canvas or a workspace from a newer version is not opened. Either way nothing in it is lost.
- Every one of these shows a message in plain words.

## Deleting

Delete moves things to the trash, together with what is needed to bring them back. After 30 days, or when a person empties the trash, they are erased. Attachments stay when a page is deleted, because another page may use them. Settings, Data lists the ones nothing uses.

## Earlier versions of pages

A page keeps its earlier versions in `.aevora/history/<id>.jsonl`, one line for each: when, by whom, the title and the whole text. Typing for up to ten minutes is one version. The text as it was before the first change is one too.

They stay for 30, 90 or 365 days after they were replaced, as Settings, Data says, at most 200 for a page and 4 MB. The newest always stays. A page that is erased from the trash loses its history. "Empty the history" removes all of it at once.

**The history is not in the export.** Copy the whole folder to keep it.

## Versions of the format

Every JSON file has `format` and `version`. An older version is brought up to date step by step when it is read, and the file before is kept in the backups. This is version 1 of every format, so the steps have only been tested with made-up older files. Fields the app does not know are kept in tasks, projects, events, canvases, settings and the front matter of pages.

## Moving, backing up, leaving

The folder can be copied, synced or put under version control as it is. Settings, Data exports everything as one zip and restores it into an empty folder. Pages are Markdown, events export as `.ics`, canvases as SVG. No part needs this app to be read.

Syncing the folder between computers works for pages. Two computers that change the same list or canvas at the same time are not merged. The app keeps both versions when it sees the other one, and a sync tool may make a copy of its own.
