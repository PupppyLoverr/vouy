# Calendar direction from the owner (wins over spec.md and mock/ for the calendar)

The owner: "follow Amie's design for the calendar, I really like that."
Look at refs/2026-12-25-productivity-ui-research/amie/*todos-and-week-calendar*, *event-colour-menu*, *ai-scheduling*, *ios-drag-to-schedule*, *todo-card-timer* at full size, and study-amie-linear.md.
Follow the arrangement, density and way of working closely. Do not take its name, logo, icons, artwork, texts, blue or exact color values. No Share, Meet, accounts, AI bar or anything else that would not work here. Colors, type and icons stay Aevora's.

Left, beside the grid, in the calendar's own sidebar (`views/calendar/side.rs`, width 260 to 440, default 320):
- A row of small filter tabs with counts: All, Inbox, Today, then the projects that fit; the rest behind "More".
- Head: name of the chosen filter large (18 semibold) with its count, "Display" at the right (show done, group by project or by day, sort).
- A sunk field "New task, @project 14:00 30m" with the key N in it; the same parser as everywhere.
- Projects as folding rows: chevron, progress ring in the project's color, name, count. Open ones show their tasks: box, title, time or day at the right, length. Generous rows (34), much air. Folded state is remembered.
- The small month stays, folded at the foot, open by default when the window is 860 high or more.

Bar of the grid: crumbs "Calendar > November 2026 > W47" where month and week open a small month to jump; right: back and forward, Today, the choice of view (Day, Week, Month, Agenda) as one quiet segment, More, "New event".

Grid: very light. Heads "Mon 16" on one line in muted, only the today number in a filled rounded square in the accent. Weekend a hair darker. Only hour lines, soft. Hours small in faint. Gutter with room for the second time zone; a small "+" above the hours adds it, zones named by city. All-day row that folds. The line of now runs thin and pale over all days and strong over today, starts with a small upright mark (our half sun stays on it), and the time stands in accent in the gutter.
Events: pale fill of their color, upright bar at the left, title medium, time below, length faint at the top right where there is room; no outline, radius 6. Past ones are paler. Done tasks on the grid struck through. Tasks have a box in the block and tick there.

Drag a task from the list to the grid: a lifted tile in the task's color follows the pointer with a tilt of 2 degrees at most (none with less motion), the source row stays as a dashed ghost, the landing slot is dashed with a pale fill and says the hours it will get. Existing blocks move and stretch the same way. Hovering a planned task in the list lights its block, and the other way round.

New or opened event: one compact popover beside the block made of full-width rows parted by hairlines: title large; Event or Task; day, hours, all day, repeat; place or link; project; note. At its foot one bar of quiet icon buttons (color, reminder, project, more) and Save. The color menu lists dot, name and a key 1 to 9 at the right that picks at once, the default first with a tick.

Keys on the grid: D W M A for views, T today, N new task, E new event, arrows, 1 to 9 color of the chosen event.
It must feel as finished as the reference: check spacing against the picture at the same window width, light and dark.

## Added later: more pictures (refs/amie-more/, from amie.so on 2026-12-25)
`fr-calendar_crusher.png` (a full week), `img/nav.jpg`, `page-calendar-01.png` (blocks), `fr-priority.png` (dark list), `documentation_features_tasks.html`. These win where they differ from the text above.
- Events fill the column from edge to edge but for a small gap at the right; one hour block is title and time close together at the top left, not centered. Radius small (4 to 6). Fill clearly tinted, bar thin and upright, inset, in the strong color.
- Overlapping events: the later one lies over the earlier, narrower and to the right, with its own bar, and the text of both stays readable.
- Past events: same color at about half strength with the title struck through. (In Aevora only the paler color: struck means done here.)
- Very short ones are one line.
- Bar over the grid is thin: "March 2026", quiet "W14" chip, small back and forward right beside it, then the rest at the right.
- Day names in muted medium, today's name in full ink with the number in the filled square. Weekend columns visibly darker than the others. No lines stronger than the hour lines.
- The now line: 1 px pale across the week, 2 px strong over today, upright mark at its left end, time in the gutter in the same color.
- Rows of the task list on hover: labelled buttons with their key over the right end of the row: "Priority P", "Plan H", more. P steps the priority, H opens the plan menu, D done, for the chosen row. Important ones carry a mark before the time and stand first.
- The list in dark: ground nearly black, field a little lighter with N in a key cap, rows 34 high, no lines.
Icons: Vouy's own files are used now (branch pkg-icons).
