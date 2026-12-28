# Features

What each part of Aevora does. The list of shortcuts is at the end, and in the app with `Ctrl+/`. On macOS, read Command for Ctrl and Option for Alt.

What it does not do is in [known limitations](limitations.md).

## Everywhere

- **Rail** at the left edge: Home, Calendar, Tasks, Notes, Documents, Canvases, Projects, search, "New", and at its foot Agents, Trash and Settings.
- **Sidebar** beside it, with what belongs to the place you are in: your lists and projects, the small month, the notes by day, the folders. It can be hidden. Under 760 points it lies over the page.
- **Tabs**: each remembers its way back. Click with `Ctrl` to open something in a new one. They come back at the next start. Settings can turn them off.
- **Favorites**: tasks, pages, canvases and projects with a star stand in the sidebar of Home. Drag them into order.
- **Command palette** (`Ctrl+K`): what you have by name, every command, and what you typed as a new task, note or event. `Tab` narrows it to one kind, `Ctrl+Enter` opens in a new tab.
- **Quick capture** (`Ctrl+Shift+Space`): a task, an event or a note from anywhere in the app. What was understood is marked while you type.
- **Details** open beside the page: of the task or event you click, or of the page or canvas in front of you.
- **Undo**: tasks, events, projects, deleting, and the icon and star of a page share one history. What an agent did is not in it, and it has its own Undo. Every page and every canvas has its own history too. Emptying the trash cannot be undone, and the app says so.
- **Saving** is automatic, a moment after you stop, or at once with `Ctrl+S`. "Not saved" shows when it did not work, with the reason, and it is tried again.
- **Links**: a task or an event can point to anything else, and notes and documents to each other. Each shows where it is linked from.
- Light and dark, or like the system. Size, height of rows, less motion.

## Home

Home is today, on one page:

- The date, with one sentence about what is left to do.
- The events that are not over, with "Open link" when there is a link.
- A line to add a task, then the groups **Late**, **Today**, **This evening** and **Done today**. "Move to today" takes all late ones along. A row can be dragged to another group.
- The journal of today.
- Beside it, where there is room, **the day by its hours**: events and planned tasks, and the free time that is left. Drop a task on an hour to plan it there. Draw over free time, or double click, to add something. In a narrow window "Show the day" opens it.

The arrows in the bar go to other days. A day before shows what was done and what was left open.

A new workspace is empty and says where to start. An example, a small garden project, can be added on the welcome page or in Settings. It can be removed in one step, also after you changed it. What you made yourself stays.

## Tasks

- A task has a title, a description, steps, a planned day with an hour, a length, a last day (due), a priority, a state, tags, a project, and links to anything else. "This evening" and "Someday" are plans too.
- Lists: Inbox (no day and no project), Upcoming, Someday, All tasks, Completed, each project and each tag.
- Four ways to look at them: **List** in groups, **Board** in columns by state, priority or project, **Week** with the days beside each other and how full each is, and **Matrix** by important and soon. Dragging a task changes what its new place stands for. Each list remembers its way, its filter and its groups.
- One line is enough: `Call the plumber friday 14:00 30m !high #home @Kitchen` sets the day, hour, length, priority, tag and project. `by friday` sets the last day. What was understood is marked in the line and shown under it before you press Enter.
- **The timer** counts the time you work on a task. It stands beside the tabs while it runs. Whole minutes are added to the task when it stops. If the app was closed meanwhile, it asks what counts. It can remind you of a rest.
- Pick several to finish, plan, move or delete them together. It is one step to undo.
- The menu of a task is the same everywhere. It can also make an event of it, turn it into a page, or copy it as text.
- A task made from a canvas object or a line in a page remembers where it came from and leads back there.

## Projects

The list shows each project with its progress, target and open tasks, in the groups Active, Later and Archived. A project has the tabs Overview, Tasks, Calendar, Pages and Canvases. The overview has the description, the next tasks, and beside it the progress, what is coming up and what happened. Deleting a project keeps its things and only takes them out of it. When it comes back from the trash, its tasks and events are in it again.

## Notes and documents

Both are Markdown files. **Notes** are a flat list for quick things. **Documents** are in folders. Both show as a table or a gallery. Click the head of a column to sort, group, filter or hide it. "+" beside the names over the list saves a view with its filter, sorting and columns.

- Write in one column. Markdown marks show only where the cursor is. Headings, lists, checkboxes, quotes, code, tables, links and images are drawn in place.
- `/` at the start of a line lists all blocks. `[[` links to another page, or makes it. Renaming a page updates the links to it.
- Select text for a small bar: bold, italic, strike, code, link, and make a task.
- Paste or drop images and files. They are copied into the workspace.
- A page can have an icon, a project and tags. `#tag` in the text counts too.
- **Beside the page** are its outline, the tasks made from it, words and file; the pages that link to it, that it links to, and that name it without a link; and its history.
- **History** keeps earlier versions, with what changed and who changed it: you, an agent or another program. "Restore this one" brings a version back, and can be undone. Settings say for how long versions are kept.
- Changes from another program are taken in when you come back to the window, also into the page that is open. When both sides changed the same page, both versions are kept.
- Files over 2 MB open read-only.
- Import Markdown files or whole folders. Export a page as Markdown, as a web page or as plain text.

**The journal** (`Ctrl+J`) has one page for each day, with the week over it. Under the text are what you finished on that day, its events and the pages that changed. A file is made only when you write something.

## Calendar

- Day, week, month and an agenda. Every visit begins at the hour set as the start of the day, or earlier when it is earlier now.
- Draw over free time, or double click, to add an event or a task in a small form. A day or hour typed into the title, such as "Lunch fri 12:30", is taken over. Drag an event to move it, and pull its edges to change the length.
- A click on an event chooses it for the keys below and opens its form. "More" opens all of it.
- All-day events and events over several days.
- Repeats: daily, weekly on chosen days, monthly by date or by weekday, yearly, with an end date or a number of times. Changing or deleting one asks: only this one, this and the following, or all.
- Times keep to the time zone of the event, also when the clocks change. The list of zones is by city, with the difference to yours. A second zone can stand beside the hours.
- Reminders at the start or before, as a message in the app and a notification of the system, with "In 10 minutes". **They appear only while Aevora is running.**
- Tasks with an hour stand between the events, those with only a day at the top.
- **The task list** stands in the sidebar: late, carried over, and without a day. Drop a task on a day or an hour to plan it. On a row, `P` changes the priority, `H` opens the days to plan it for and `D` marks the chosen one as done.
- Import and export `.ics` files.

## Canvas

An endless board. Pan with the wheel, a touchpad, Space and drag, or the middle button. Zoom with Ctrl and the wheel, from 5 to 800 %.

- **Objects**: cards, sticky notes, text, five shapes, frames, pen lines, images, web links, and live references to notes, documents, tasks, events and projects.
- **Text** on objects can stand left, centered or right.
- **Connectors** stay attached when things move. Straight, curved or with corners, with arrows, dashes and a label.
- **Select** with a click, Shift and click, or by drawing a box. Move, resize, copy (also between canvases), align, distribute, order, lock and group. Edges and gaps snap, and a grid can be turned on.
- **Mind maps**: `Tab` makes a topic below, `Enter` one beside. Fold branches, move them, connect across. A map keeps itself tidy until you place a topic by hand. From then on, tidying asks first.
- **Tidy up** as a grid, a column, along the connectors, or with connected things close together. One step to undo.
- **Turn into**: tasks (one for each object or line) or a note. The task on the canvas is the real one and can be ticked there.
- **Find** in the canvas, and a small map to get around.
- **Export** as SVG, as a canvas file, or as text, all of it or what is chosen. Import canvas files and canvases of Vouy.

How it is stored is in [canvas](canvas.md).

## Agents

Off until you turn them on. Vouy, or any other program that can start MCP servers, can then read and draw on a canvas and, if you allow it, use tasks, events and pages. You choose for each agent what it may do and on which canvases. **Agents** in the rail lists what each did, in runs. A run can be undone as a whole, as far as its steps can still be taken back. What an agent changed on a canvas is marked there. Removing objects asks you first. See [agents and Vouy](integration.md).

## Search

Everything by title and content, with the words marked. Narrow it with the buttons or by typing:

| | |
| --- | --- |
| `"spring sale"` | These words next to each other |
| `-draft` | Without this word, or `-"first draft"` without these |
| `#home` | With this tag |
| `type:task` | Only this kind: `note`, `document`, `task`, `event`, `canvas`, `project` |
| `is:open` `is:done` `is:pinned` `is:archived` | Only in this state |
| `project:garden` | Only in this project |

## Trash

What you delete stays for 30 days and can be put back. Then it is erased, or earlier if you say so.

## Settings

- **General**: the workspace, the last place at the start, reminders outside the window
- **Appearance**: light, dark or like the system, size, height of rows, width of the text, tabs, less motion, the frame of the window
- **Calendar and tasks**: first day of the week, 12 or 24 hours, start and end of the day, a second time zone, a reminder for new events, a rest after so many minutes with the timer
- **Canvas**: grid and snapping
- **Agents**: who has access
- **Data**: export everything as one `.zip`, restore it, import, how long versions of pages are kept, and attachments that nothing uses
- **Shortcuts** and **About**

## Shortcuts

| Anywhere | |
| --- | --- |
| `Ctrl+K` | Command palette |
| `Ctrl+Shift+Space` | Quick capture |
| `Ctrl+N` `Ctrl+Shift+N` | New note, new document |
| `Ctrl+T` `Ctrl+E` | New task, new event |
| `Ctrl+Shift+C` `Ctrl+Shift+P` | New canvas, new project |
| `Ctrl+1` to `Ctrl+7` | Home, Calendar, Tasks, Notes, Documents, Canvases, Projects |
| `Ctrl+J` | Journal of today |
| `Ctrl+Shift+F` `Ctrl+,` | Search, Settings |
| `Alt+Left` `Alt+Right` | Back, forward |
| `Ctrl+W` `Ctrl+Shift+T` | Close the tab, open the closed one again |
| `Ctrl+Tab` `Ctrl+Shift+Tab` | Next tab, previous tab |
| `Ctrl+Shift+Enter` | Start or stop the timer |
| `Ctrl+\` `Ctrl+Shift+I` | Sidebar, inspector |
| `F6` `Shift+F6` | Next part of the window, previous part |
| `Ctrl+Z` `Ctrl+Shift+Z` | Undo, redo |
| `Ctrl+S` | Save now |
| `Ctrl+/` | All shortcuts |
| `Ctrl+Q` | Quit |

| Lists of tasks | |
| --- | --- |
| `N` | New task |
| Up, Down, Page Up, Page Down, Home, End | Move. With Shift, pick. |
| `Space` | Done or not done |
| `Enter` | Open |
| `1` `2` `3` `0` | High, medium, low, no priority |
| `T` `E` | Plan for today, for this evening |
| `D` `L` `P` `S` | Plan, length, project, state |
| `F2` | Rename |
| `Ctrl+A` `Delete` `Esc` | Pick all, delete, pick nothing |

| Lists of notes and documents | |
| --- | --- |
| Arrows, Home, End | Move |
| `Enter` | Open |
| `N` `F2` | New page, rename |
| Ctrl or Shift and a click | Pick several |
| `Ctrl+A` `Delete` `Esc` | Pick all, delete, pick nothing |
| `Ctrl+F` | Filter |

| Calendar | |
| --- | --- |
| `D` `W` `M` `A` | Day, week, month, agenda |
| `T` | Today |
| Left, Right | Period before, period after |
| Shift and arrows | Move the cursor through days and hours |
| `E` or `Enter` | New event there |
| `N` | New task |
| `+` `-` | Higher or lower hours |
| `1` to `9` | Color of the chosen event |
| `Alt+Up` `Alt+Down` | The chosen event 15 minutes earlier or later |
| `Alt+Shift+Up` `Alt+Shift+Down` | The chosen event 15 minutes shorter or longer |
| `Ctrl+D` `Delete` | Duplicate, delete the chosen event |

| Pages | |
| --- | --- |
| `Ctrl+B` `Ctrl+I` `Ctrl+Shift+X` | Bold, italic, strike |
| ``Ctrl+` `` `Ctrl+Shift+K` | Code, link |
| `Ctrl+Alt+1` to `3` | Heading |
| `Ctrl+Enter` | Checkbox: add, tick |
| `Tab` `Shift+Tab` | Indent, outdent |
| `Shift+Enter` | New line in the same item |
| `Ctrl+F` | Find in the page |
| `/` `[[` | Blocks, link to a page |

| Canvas | |
| --- | --- |
| `V` `H` | Select, hand |
| `C` `S` `T` | Card, sticky note, text |
| `R` `O` `F` | Rectangle, ellipse, frame |
| `A` `P` `E` `M` | Connector, pen, eraser, mind map |
| Arrows | Move by 1, with Shift by 10. On a topic, go to the next one. With nothing chosen, move the view. |
| A tool key, then `Enter` | Place the object in the middle of the view |
| `Alt` and arrows | Choose the nearest object that way, with Shift add it. With nothing chosen, back and forward. |
| `Tab` | Topic below, or the next object |
| `Enter` | Topic beside, or open and edit |
| `F2` | Edit |
| `.` | Fold or unfold a branch |
| `Ctrl+A` | Choose everything |
| `Ctrl+D` `Delete` | Duplicate, delete |
| `Shift+A` | Connect what is chosen |
| Menu key or `Shift+F10` | Open the menu of what is chosen |
| `Ctrl+G` `Ctrl+Shift+G` | Group, ungroup |
| `Ctrl+Shift+L` | Lock or unlock |
| `Ctrl+]` `Ctrl+[` | To the front, to the back |
| `Ctrl+0` `Ctrl++` `Ctrl+-` | 100 %, larger, smaller |
| `Shift+1` `Shift+2` | Show everything, show what is chosen |
| `Ctrl+F` | Find |
| `F6` `Shift+F6` | Go to the tools and bars, and back |
| `Alt` while dragging | Drag a copy |
| `Esc` | One step back: the drag, the tool, the selection |
