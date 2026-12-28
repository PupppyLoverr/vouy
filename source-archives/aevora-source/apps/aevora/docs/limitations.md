# Known limitations

## Text

- **Sentences in Arabic, Hebrew and other right-to-left scripts are drawn with their words in the wrong order.** Each word by itself is right. The cursor does not move through such text correctly either. This comes from the UI library, egui 0.38 ([#1016](https://github.com/emilk/egui/issues/1016)). What is typed is stored correctly, so other programs show it right.
- Emoji are drawn in one color, and one that is put together from several is drawn as its parts.
- Other scripts, such as Japanese or Korean, use the fonts of the system. Without one that has the letters, boxes are drawn.
- There is no spell checking.
- Opening a page does not put the cursor into its text, except the journal of today. Click into it or press `Tab`.
- There is no italic cut of the typeface. Italic words are slanted by the program.
- A page over 2 MB, or with a line over 200 KB, opens as plain text, read-only and without find.
- Tables are drawn as tables and edited as text.
- What can be undone in a page or on a canvas is forgotten when the app closes. For pages the last 50 are remembered, or fewer when they are large, for canvases the last eight. The history of a page stays.
- Moving pages between folders is not undone by `Ctrl+Z`. A page that is moved alone leaves the pictures beside it behind. Moving or renaming the folder takes them along.
- Input methods for Chinese, Japanese and Korean were tested with simulated events only.

## Tasks and undo

- Favorites have no undo, apart from the star of a page.
- Emptying the trash or the history of pages cannot be undone.
- `Ctrl+Z` on a canvas takes back the last step, also when an agent made it.
- A project keeps its place in the list when it comes back from the trash. One that an older version deleted comes back at the end.

## Reminders

- They appear only while the app is running. One that came due while the computer slept is shown afterwards if it is less than an hour old. There is no background service.

## Calendar

- There is no connection to online calendars. Events come in and go out as `.ics` files.
- Some rules in such files cannot be kept: hourly repeats, several days of the month, week numbers and the last working day. The first date is taken over and the import says what it left out.
- Importing the same file twice makes copies.
- A time zone that a file describes with rules of its own, under a name that is not in the zone list, is not worked out. Such times are read as local times, and the import says so.
- In a narrow week, titles of events that begin less than half an hour apart can be cut to a few letters. The whole title shows under the pointer.
- Guests, attachments and to-dos in a calendar file are not taken over.

## Files

- Nothing is encrypted.
- Changes that another program makes to the files are seen when the window comes to the front, not while it stays there. Changes by a connected agent are seen at once.
- Two computers that change the same list or canvas at the same time are not merged. Both versions are kept, and a list that was kept beside the other has to be compared by hand. When a list was changed by another program and is read again, the steps to undo start afresh. See [storage](storage-and-privacy.md).
- Export, restore and the search for unused attachments hold the window up while they work, about half a second for 5000 pages.
- The first time a page from another program is changed here, its line ends are made uniform, a byte order mark is dropped, and `id`, `created` and `updated` are added at the top. Opening it changes nothing.
- When a file with the list of what was deleted is damaged, Trash does not show what was in it. The pages and canvases themselves stay in `.aevora/trash`.
- When the app is killed while a page is being renamed or moved, the page can have its new name with the text of the last save, or be in both places. No text is lost.
- An empty folder where a drive was mounted before looks like a new workspace.
- Attachments stay when the last page that uses them is deleted, until a person clears them in Settings.

## Canvas

- At most 50 000 objects and 100 000 connectors, and 100 000 bytes of text in one object.
- The layout that pulls connected things together takes about 0.2 seconds for 2000 objects and several seconds for 50 000.
- Topics that are locked can end up under others when a map is arranged.
- Two connectors between the same two objects lie on top of each other.
- Words inside an SVG picture are not drawn.
- A screen reader is told about 500 objects at most, those in view.
- On a very busy computer, words typed right after a double click can be taken for the keys of tools.
- A picture that could not be read is tried again after the next start.
- `Shift+Alt` and an arrow, which adds the next object to the choice, is taken by some window managers. `Shift` and a click does the same.
- `Alt` and a drag, which makes a copy, moves the window with some window managers. `Ctrl+D` copies too.
- Two people cannot work on one canvas at the same time.

## Agents

- What a person allows an agent limits what goes through Aevora. An agent that may also run commands on the computer as you can read the files directly, as with any other folder.
- When a person and an agent change the same text at the same time, the text of the person stays.
- Taking back an older step of an agent leaves things alone that were changed after it.
- Steps on a canvas can be taken back after a restart too. For tasks and pages, "Undo" of an agent works only until the app closes. After that the history of the page still has the text before.
- Requests are worked on in the window's own thread. An ordinary one takes a few milliseconds. A very large batch can hold the window up until it is given up after 3 seconds.
- A person can allow something once or always, not for one session.
- An agent sees the one workspace its access is for. It cannot list others.
- While a question of an agent is on the screen, the page behind it no longer counts as being written in, so an agent may change it.
- One call with millions of very small values can take some hundred megabytes for a moment, in the process of the agent and not in the window.

## Platforms

- Tested on Linux x86_64, with the tests and on a virtual screen. The Windows program is built on Linux and was tried under Wine, not on a real Windows. The app has not been built or run on macOS. See [packaging](packaging.md).
- The window needs OpenGL.
- With a driver that draws in software, the app takes more memory than the 100 MB it aims for. See [performance](performance.md).
- The app was tried only on a virtual screen with software drawing under X11. Not tried: a real graphics card, Wayland, a touch screen, a pen, a real screen reader. The accessibility tree itself is tested.

## The name

- "Aevora" is a working title. Other products use it, among them an AI memory app, a focus timer and a desktop shell. The name is kept in one file so that it can change.
