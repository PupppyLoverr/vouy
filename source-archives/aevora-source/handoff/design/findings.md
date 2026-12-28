# Findings of the two reviewers. Each has a number.

## 1. [data loss or security] The history drops the old text of a page that was not changed for longer than the limit
Where: apps/aevora/crates/core/src/history.rs:193 (record, `at: since.min(now)`) and :324 (first_kept)
How: Proved by a test in the scratch copy. Steps: a note with `updated:` 200 days ago and the default limit of 90 days, open the workspace, set_body to another text, close the version, list the versions. Seen: only ["gone wrong"], the text before is gone from the history for good. Expected: ["gone wrong", "the old text"]. The same test with a page of 10 days ago passes. The text before is stored with the old time of the page, so it is trimmed as soon as the new version is closed (10 minutes, or leaving the page). This hits exactly the old pages for which a person needs the history, and also changes made by agents or other programs.
Fix: Count the age of a line from when the next line replaced it, not from when it was written: in first_kept compare lines[first + 1].0 with the oldest time. The text before then stays for the full number of days after the change. Add the test above.

## 2. [data loss or security] After a crash the history is cut to 90 days although 1 year is chosen
Where: apps/aevora/crates/core/src/history.rs:128 and :141 (History::load sends with Limits::default()); the setting comes only later, in crates/desktop/src/shell.rs:178
How: Proved by a test in the scratch copy. Steps: a history file with lines 300, 200, 100 and 5 days old plus an `.open.json` as a crash leaves it, open the workspace, set limits.days to 365 as the shell does, save, list the versions. Seen: 2 versions. Expected: 5. Without the `.open.json` all 4 stay, so only a start after a crash does it. The lines are removed from the disk for good.
Fix: Do not trim in load: only append the recovered lines there and leave trimming to the next send, when the limits of the settings are known. Or give the days to Workspace::open.

## 3. [data loss or security] A version that cannot be written is lost, and its safe copy is removed too
Where: apps/aevora/crates/core/src/history.rs:230 and :244 (send: AppendLine, then Remove of the open file); crates/core/src/workspace.rs:1015
How: Proved by a test in the scratch copy. Steps: write a version so that its `.open.json` is on the disk, make the `.jsonl` impossible to write (a folder in its place, standing in for a full disk or missing rights), close the version, make the place free again. Seen: AppendLine fails, the `.open.json` is removed all the same, and the version is in neither file. Expected: the `.open.json` stays, or the line is tried again. The failure is only reported once as a notice and never retried, and track.last believes that the line was written. The page file itself is not harmed, only the earlier version is lost.
Fix: Remove the open file only when the line was written: one job that appends the line and then removes the open file, so that an error leaves the open file for the next start.

## 4. [broken] The question about a timer that ran on can wipe newer work or book time on another task
Where: apps/aevora/crates/desktop/src/timer.rs:158 (keep_time) and :166 (ask_about_timer); Cmd::KeepTime(u32) in crates/desktop/src/shell.rs:62
How: Shown line by line, not run. The message has no end (toast.rs:94, f64::INFINITY), KeepTime names no task, and start_timer, pause_timer and stop_timer do not take it away. Case 1: close the app while the timer runs on A, open it again, leave the message, press play on the pill, work an hour, then press "Keep", "All" or the cross of the message. keep_time sets banked to the old minutes and started to None, then stops: the hour is gone. Case 2: leave the message, start the timer on B (this already books the kept minutes on A), then answer. B loses its own time and gets the minutes of A, so they are counted twice. Expected: the answer only concerns the time away on A.
Fix: Take the message away when the timer is started, paused or stopped, with toasts.drop_offers(|cmd| matches!(cmd, Cmd::KeepTime(_))), or put the task into the command and add only the missing minutes to that task.

## 5. [broken] "Restore this one" on a very large page says Restored and does nothing
Where: apps/aevora/crates/desktop/src/views/pages/page.rs:326 (restore), :211 (hand_over) and :1058 (sheet); crates/desktop/src/views/pages/inspector.rs:180 and :212
How: Shown line by line, not run. Steps: a page grows over 2 MB, or gets a line over 200 KB, through an agent or another program, so it is shown as plain text. Open the History tab of the panel, choose the version before, press "Restore this one". Seen in the code: sheet returns to the plain view before it shows the chosen version, restore changes the hidden empty editor, hand_over returns at once because plain is set, and the message "Restored. Undo brings the newer text back." appears. The page is unchanged, and undo is refused for such a page too. Expected: the earlier text is back, or the button is not there.
Fix: For a plain page write the text straight with pages.set_body and open the page again, or do not show the button there. Show the message only when the text was handed over.

## 6. [small] The History tab always says 90 days
Where: apps/aevora/crates/desktop/src/views/pages/history.rs:71
How: Shown by line. Steps: choose 30 days or 1 year for the history in the settings (KEEP in views/settings/data.rs:64), open the History tab of a page. Seen: the fixed text "One is kept for each pause in the writing, for 90 days." Expected: the number of days that is chosen. With 30 days a person trusts in versions that are already gone.
Fix: Build the sentence from shell.config.history_days, with the same words as in the settings.

## 7. [data loss or security] Ctrl+Z after Put back removes an unrelated older thing
Where: Trash, Put back, then Ctrl+Z
How: Add the task "Learn to knit" in Someday. Later delete another task, open Trash, press Put back on it, press Ctrl+Z. Seen twice (once after putting back a task, once after putting back a note): the message says "Undone: Add task", the item put back stays, and in the first run the Someday count went from 1 to nothing: the older task is gone and is not in the trash. The message does not name it. Ctrl+Shift+Z brings it back. A third time, after putting back a project, Ctrl+Z on Today said "Undone: Delete Spring cards" although it was already back. Expected: Ctrl+Z undoes the Put back, and nothing else.
Fix: Record Put back as a step of its own in the undo list, and name the thing in the message ("Undone: Add Learn to knit").

## 8. [broken] Undo of page text is lost after going to another tab or page
Where: Notes, any page
How: Open Bed layout, type "zebra" at the end, go to another tab and back, press Ctrl+Z. Seen twice: "There is nothing to undo on this page." and the text stays. Expected: undo goes on working. The page history still has older versions.
Fix: Keep the undo list of each page while the app runs.

## 9. [broken] Project, Calendar tab: two bars are drawn over each other
Where: Projects, Garden plan, Calendar
How: Open a project and click Calendar. Seen 3 times, with the side panel open and closed: "December 2026" lies over the tabs Overview and Tasks, and the Today box covers the inspector button, More and the orange New button. Expected: both can be read and clicked.
Fix: Inside a project, draw the month name and its steps in a row of their own under the project bar.

## 10. [broken] L and D type their own letter into the menu they open
Where: Tasks, list, keyboard
How: All tasks, arrow down to a row, press L: the field already holds "l" and says "No length is meant by this.", with no choices (seen twice). Press D: the field holds "d", "No day is meant by this.", and Today, Tomorrow and Next week are gone (seen once). Typing after it does replace the letter. Expected: an empty field with the choices.
Fix: Drop the text event of the key that opens the menu.

## 11. [broken] Task details stay open over other places
Where: Side panel of a task
How: Click a task on Today, then go to Calendar, Agents, Notes, a page, Search or Settings, or change the tab. Seen many times: the panel with the task still takes the right side, also next to Shortcuts and Search, and in place of the page's own panel. Expected: it belongs to the place where it was opened.
Fix: Close the panel when the place changes, or keep it per tab.

## 12. [broken] Escape does not close task details opened with the mouse
Where: Today, wide window (1440 points)
How: Click a row, press Escape. Seen 3 times: the panel stays. After Enter from the keyboard, and in the narrow windows tried (450 and 900 points), Escape does close it. Expected: Escape always closes it.
Fix: Handle Escape for the panel whenever no field or menu wants it, not only when the row has the keyboard.

## 13. [broken] The planned total of today counts a task planned for another day
Where: Today, head of the list
How: "Water the seedlings" is due today. Plan it with "mon 9:30 30m". Seen twice: the row says Mon, but the head goes from "30 min planned" to "1 h planned". Expected: only what is planned for today counts.
Fix: Leave out tasks whose planned day is another day when adding the lengths.

## 14. [broken] Ctrl+J opens the journal without a caret
Where: Journal
How: Press Ctrl+J and type at once. Seen twice: the text goes nowhere; one must first click "What was today like?". Expected: writing starts right away.
Fix: Give the text of today the keyboard when the journal is opened.

## 15. [broken] Quick capture: a click on the kind that is already chosen stops typing
Where: Quick capture (Ctrl+Shift+Space)
How: Open it, click the kind that is already on (Event or Task), type. Seen twice: nothing arrives, the caret is gone, and Enter does nothing. A click on another kind keeps the caret. Expected: typing goes on.
Fix: Give the field the keyboard after every click on Task, Event or Note.

## 16. [broken] Matrix says "It stays here" while the task moves
Where: Tasks, Matrix
How: Drag the late task "Ask about the greenhouse key" from Quick ones to Plan a day for it. Seen twice: the message is "It stays here: it was due on 24 December", but the task is now in Do now. In the first run its priority had become High. The message has no Undo button (Ctrl+Z works). Expected: it does not move, or the message says what happened.
Fix: Say "Moved to Do now: it was due on 24 December" with Undo, or leave the task alone.

## 17. [broken] Keys 1 to 9 and Delete do nothing to an event chosen with the mouse
Where: Calendar, week
How: Click an event, close the popover with Escape, press 5, 8 or Delete: nothing. With the popover open 1 to 9 do nothing either. Each key was tried once. The direction says 1 to 9 color the chosen event.
Fix: Keep the event chosen after its popover closes, with a visible ring, and let the keys work on it.

## 18. [broken] Empty ground in the Day panel of Today does nothing
Where: Today, Day panel
How: Drag over free hours or double click there. Tried twice each: nothing happens. In the calendar the same makes an event. Expected: the same quick entry.
Fix: Open the quick entry from drag and double click in the Day panel, too.

## 19. [ugly] Day panel can open below the current time and the next event
Where: Today, Day panel
How: At 06:28, with an event at 07:00, open Today. Seen after two starts and on several visits: the panel begins at 08:00, so the line of the current time is out of sight and only the end of the 07:00 event shows. On other visits the same panel began at 00:00.
Fix: Begin at the earliest of now, the next event and the hour in the setting Day starts, and always the same way.

## 20. [ugly] Calendar opens at different hours, not at the hour in the settings
Where: Calendar, week
How: The setting says "Day starts 08:00. The calendar opens at this hour." Seen at about 06:25: the first visit after a start began at about 05:00, a later visit in the same run began at 00:00, so that half of the grid was empty night. Expected: the same start each time, at 08:00 or a bit before now.
Fix: Scroll to the hour of the setting, or to now if it is earlier, on every fresh visit.

## 21. [ugly] At 900 points the timer lies over the tabs
Where: Tab strip, window 1800 pixels wide at scale 2, Calendar, timer running
How: Make the window 900 points wide with a timer running and open Calendar with its wide sidebar. Seen on two visits: the timer covers the end of "2 more" and the plus for a new tab is gone. In other places with a narrower sidebar it fits.
Fix: Count the timer when the strip is laid out, and drop its title when room runs out.

## 22. [ugly] The same journal page has two names
Where: Notes, list and page
How: In All notes the row reads "Friday, 25 December". Click it: the page, its tab and the breadcrumb are called "2026-12-25", and it opens as a plain note without the week strip. The palette also lists "2026-12-25". Seen twice, wide and narrow. Expected: one name and the journal view.
Fix: Open such rows in the Journal on that day, and use the readable name everywhere.

## 23. [ugly] Two different Today pages
Where: Home and Tasks, Today
How: The Tasks button in the rail opens a Today with another order, no events and the tab title "Tasks for today". The spec says this place opens Home. In Week view its head reads "Today 21 to 27 December" and it also lists tasks without a day.
Fix: Let Today under Tasks open Home and let the Tasks button go to All tasks, or name the week view "This week".

## 24. [ugly] Every card in the week view says "No length"
Where: Tasks, Week
How: Open Week: each card without a length says "No length", also done ones, and next to a date it is cut to "No leng...". Seen on every visit, wide and narrow. Rule 3 says that things not set are not shown.
Fix: Leave the words out.

## 25. [ugly] Narrow week view of tasks starts on Monday and cuts the list above
Where: Tasks, Week, 450 and 500 points wide
How: Open Week on a Friday at 900 or 1000 pixels at scale 2: only Monday to Wednesday show, today is out of sight, and the third card under "No day" is cut through its title. At 900 points it does start near today, but the card is cut as well.
Fix: Scroll to today first, and let the No day list end at a whole card or fold away.

## 26. [small] "All day" and its arrow run together in narrow windows
Where: Calendar with 3 days, 450, 500 and 900 points wide
How: Look at the left column: the arrow lies on the y of "All day" and touches the edge. Seen at all three widths.
Fix: Hide the arrow there or make the column a little wider.

## 27. [ugly] Task menus differ between places
Where: Today and Tasks, right click on a task
How: On Today the menu has Next week, Length, Make an event of it, Turn into a page, Copy as text and Move to the trash. In Tasks none of these are there, the order is another one and the last row says "Delete", although the message after it says "Moved ... to the trash".
Fix: Use one menu for a task everywhere.

## 28. [ugly] Search shows the same canvas twice
Where: Search page (Ctrl+Shift+F)
How: Search for "gar": Garden map stands there twice, once with "21 objects" and once with "The garden", and counts as 2 canvases. Times in the results use a dash ("10:00 – 12:00") where the app writes "10:00 to 12:00". Seen once.
Fix: Join the hits of one canvas in one row, and write times as elsewhere.

## 29. [ugly] A typed time is not understood in the title of a new event
Where: Calendar, quick entry
How: Press E, type "Tea today 06:35", Enter: the event is called "Tea today 06:35" and is at 07:00. Quick capture and the palette do understand it. Seen once. The spec does not ask for it, but people will expect it.
Fix: Read day, time and length in this title, too, and show them in the rows below.

## 30. [small] Quick capture marks !high for an event but drops it
Where: Quick capture, Event
How: Type "Milk friday !high #home" with Event on: !high gets a red mark, but no chip appears, and the saved event is just "Milk" without priority or tag. Events made here are also grey, those made in the calendar are blue. Seen once.
Fix: Only mark what will be kept, leave other words in the title, and use one default color.

## 31. [ugly] Calendar sidebar has no labelled buttons on a row
Where: Calendar, sidebar, pointer on a task
How: Point at a task: no "Priority P" and "Plan H" buttons appear, though the direction asks for them. Checked in pictures and by a search in the code.
Fix: Add the two buttons.

## 32. [ugly] One length moves all days and cuts titles in the calendar sidebar
Where: Calendar, sidebar
How: Give one task a length: all day words move left, titles are cut ("Ask about the greenhou...", "Choose the envelope co..."), and an almost empty column stays at the right. Seen on every visit after that.
Fix: Do not reserve a column for lengths; show the length only in its own row.

## 33. [ugly] A change in the event popover does not show on the block
Where: Calendar, popover of an event
How: Change the color or time in the popover: the block in the grid stays as it was until Save. Expected: it follows at once.
Fix: Draw the block from the values in the popover while it is open.

## 34. [ugly] Stretching an event hides its title
Where: Calendar, lower edge of an event
How: Pull the lower edge: the block turns into an empty dashed orange box with only the time. Moving shows a proper tile with title and color.
Fix: Use the same tile for stretching.

## 35. [ugly] Events at the same time stand side by side with cut titles
Where: Day panel and calendar
How: Make three events that overlap: they become narrow columns with "Te...", "Tea...", "Plant the raised b...". Seen in the Day panel and in the grid. The direction wants them to lie over each other.
Fix: Lay them over each other with a small step, so that titles stay readable.

## 36. [ugly] The list of time zones starts with raw names
Where: Calendar, second time zone
How: Open the list: it begins with "Etc/UTC" and "Africa/Abidjan". After choosing, the name is good ("Tokyo"). The direction says zones are named by city.
Fix: Show city names with the difference to local time, common ones first.

## 37. [small] The favorite star turns orange
Where: Page bar
How: Star a page: the star is orange, in light and dark. Rule 2 names the star as something that is not orange.
Fix: Fill it in the text color.

## 38. [ugly] The stop button of the timer looks like a checkbox
Where: Task details with a running timer
How: Start a timer and open the task: Stop is a small hollow rounded square. The play button in the row of that task also stays, does nothing and still says "Start the timer".
Fix: Use a filled square, and show pause in the row of the running task.

## 39. [ugly] A new table shows raw bars and the selection bar covers text
Where: Notes, slash menu, Table
How: Insert a table: "|" signs show around the cells while the caret is in it, and the selection bar opens by itself over the line above.
Fix: Hide the signs while editing, and open the bar only for a real selection.

## 40. [small] A saved view shows the full count and hides how to rename it
Where: Notes, saved view
How: Open the saved view "By garden": the head says "Notes 11" while 4 are listed. A right click on its tab word does nothing (tried on and off, 3 times). Rename and Remove are only in the More menu at the right.
Fix: Count what is shown, and open the same rows with a right click on the word.

## 41. [small] A project that is put back goes to the end of the list
Where: Sidebar, Projects
How: Move Spring cards (second of three) to the trash and put it back: it is now the last one. Its tasks come back to it correctly. Seen once.
Fix: Remember its place.

## 42. [small] An icon or favorite of a page cannot be undone
Where: Notes, page
How: Set an icon on Bed layout, press Ctrl+Z: "There is nothing to undo on this page." Seen once, not checked cleanly.
Fix: Put these changes in the undo list.

## 43. [small] Keyboard row: grey patch and scrollbar over the ring
Where: Tasks, list
How: Move with the arrow keys: the buttons at the right stand on a patch of another color, and the scrollbar runs over the right edge of the focus ring. Seen in light and dark.
Fix: Give the patch the color of the row, and end rows before the scrollbar.

## 44. [small] Small words and signs that are off
Where: Several places
How: "Due Yesterday, late" and "Task added to Tomorrow" have a capital in the middle. The tab menu cuts "Open the closed tab a...". While typing a task, times and !high are tinted but @project and #tag are not. History draws a stray green square above an added line, and "Restored. Undo brings the newer text back." stays after undo. An event is listed under "Tasks from here" in the page panel. Plus and minus next to "Day" are zoom but read as add.
Fix: Correct each one; they are small.

## 45. [small] The link menu has no row to make a new note
Where: Notes, typing [[
How: Type "[[see": matches show, but not the last row "Make the note: ..." from the spec. Not tried with a name that has no match.
Fix: Always end the menu with that row.
