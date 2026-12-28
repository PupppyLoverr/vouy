# Aevora: one calm surface

Design and build specification. All app paths are under `/home/user/vouy/apps/aevora`; `ui/` = `crates/desktop/src/`, `core/` = `crates/core/src/`, `bridge/` = `crates/bridge/src/`. Pictures: `mock/*.png` beside this file (light and dark). Exact CSS numbers: `mock/lib.js`. Colors in code form: `tools/tokens.js`. New icons: `icons/*.svg`. Current state of the code: `app-map.md`. All pictures on one sheet: `mock/all.png`. What the two reviews changed and what was refused: `decisions.md`.

When this text and a picture differ, this text wins. When this text is silent, copy the picture. When both are silent, do what the app does today.

## 0. Rules

1. **Look.** Neutral grey frame, white sheet, one sans family, hairlines. No serif, sky, sunset, big titles, bands, or card around something that can be a row.
2. **One accent, and rarely.** Ember orange marks only: the one filled main button of a view, today's box, the now line with its half sun and time, the keyboard ring, the drop place, chosen objects on a canvas, the mark, the current icon in the rail, a switch or radio that is on, and links inside written text. Nothing else: not the sidebar, not group heads, not loads, not the timer, not the favorite star, not the caret. A chosen row is grey, never orange. An agent is purple. Done is green. Late is red.
3. **Text leads.** Row titles are ink, everything beside them is small and `faint`. Things that are not set are not shown in a list (no "No date").
4. **Everything shown works.** No avatars, sharing, sync, AI or integrations. Nothing uses the network. A link in an event opens only on click, in the system's browser.
5. **Nothing jumps.** Columns at the right of a row have fixed widths. Hover actions replace the side text in the same place and never move the title.
6. **Keyboard first.** Each control is reached with Tab, has a spoken name and shows the ring. Each menu shows the shortcut where one exists.
7. **Old workspaces open.** Only new optional fields, no version step. An older app keeps them in `extra` (tasks, projects) or as unknown front matter (pages).
8. Words: short, plain, sentence case, no exclamation marks. "They" for people.
9. Program stays under 28 MB (now 25.2). Five fonts go, no font comes.

The mark: a half sun (accent) resting on a bar (ink). In a 24 box: half disc radius 7 centered at (12, 14.5), gap 2, bar from x 3 to 21, 2.6 high, round ends. It is the same half sun as on the now line. `ui/brand.rs` draws this at every size; the app icon files stay as they are unless the lead decides otherwise.

## 1. Colors

`Theme` in `ui/theme.rs`: field names in brackets are the ones that exist now. Keep existing names where given so that views compile; rename nothing for its own sake.

| Token | Light | Dark | Use |
|---|---|---|---|
| frame (`sidebar`) | F3F3F5 | 0C0C0E | window, rail, sidebar, tab strip |
| sheet (`canvas`) | FFFFFF | 141416 | the page |
| sunk (`field`, `code`) | F6F6F8 | 1B1B1E | fields, code, quiet panels (events on Today) |
| raised (`menu`, `card`) | FFFFFF | 1D1D20 | menus, dialogs, board cards, secondary buttons |
| hover | EBEBEE | 1E1E22 | under the pointer |
| press | DEDEE3 | 2C2C31 | held down |
| selected | E4E4E8 | 26262A | current place in rail and sidebar; a button that is on |
| picked | EFEFF2 | 232327 | chosen row on the sheet; keycaps |
| chosen | EFEFF2 | 2A2A2E | highlighted row in raised things (menus, palette) |
| track (new) | EFEFF2 | 1B1B1E | ground of segments |
| seg_on (new) | FFFFFF | 36363C | the segment that is on |
| line | E7E7EB | 26262A | dividers, outline of the sheet |
| line_strong | D6D6DC | 38383E | outline of buttons, chips, raised things |
| text | 18181B | EDEDF0 | titles, page text |
| soft | 3D3D44 | C8C8CE | sidebar rows, second text |
| muted | 55555E | A6A6AF | icons, labels, inactive tabs |
| faint | 62626C | 96969F | side facts, counts, placeholders |
| off (`toggle_off`, new `box_line` same value) | 7E7E88 | 787882 | outline of checkboxes and fields, switch off, connectors. Never text |
| accent | C2440E | FF8B4F | see rule 2 |
| on_accent | FFFFFF | 231006 | on filled accent |
| accent_text (new; `link`) | A8390A | FFA273 | links in written text, time of now, words on the drop place |
| accent_wash (new) | FCEDE4 | 33201A | drop place |
| strong / on_strong | = accent / on_accent | same | primary button |
| good | 1F6F43 | 7FD3A0 | text |
| good_fill (new) | 2B8455 | 4FAE7A | ticked box; its check is FFFFFF / 141416 |
| warn | 7F4A00 | EBC06B | text |
| danger | B3261E | FF9187 | text; late |
| agent | 5B45B0 | B5A4F2 | what an agent did |
| selection | F8D9C9 | 55301F | selected text |
| scrim | 18181B at 24 % | 000000 at 55 % | under palette and dialogs |
| weekend (`night`) | FAFAFB | 111113 | weekend columns, hours outside the day |
| lane (new) | F6F6F8 | 18181B | column of a board |
| lane_card, lane_edge (new) | FFFFFF, E7E7EB | 232327, 2F2F35 | card on a board and its edge |
| board (new) | F7F7F9 | 101012 | ground of a canvas |
| dots | D9D9DF | 2C2C31 | grid of a canvas |
| tip / tip_text (new) | 26262B / FFFFFF | F0F0F2 / 18181B | tooltip |

`sun_high`, `sun_low`, `on_sun` become accent, accent, on_accent and are marked deprecated; the lead deletes them in step L (section 11).

**Tints** (solid: bars, dots, icons; paper: events, sticky notes, chips; wash: past events, done blocks, canvas frames, gallery cards; text: on paper and wash). `core/canvas/svg.rs` holds a copy and must equal these.

| Tint | Light solid, paper, wash, text | Dark solid, paper, wash, text |
|---|---|---|
| Neutral | 71717A E9E9ED F5F5F7 2C2C32 | A1A1AA 303036 1F1F23 E6E6EA |
| Red | D3453D FBE1DE FDF2F1 7A1D17 | F0776E 4A2623 2A1C1C FFDAD6 |
| Orange | D4611E FCE4D3 FEF3EB 76320A | F59354 4A2E1D 2A1F19 FFE1CE |
| Yellow | A87B0A FAEDBE FDF8E6 584000 | E0B84C 423618 272318 FBE9B7 |
| Green | 2F8F5B DAF0E1 EFF8F2 14502C | 6CC58A 203F2C 192520 CFF3DA |
| Teal | 17857F D4EFEC ECF8F7 0B4B48 | 56C2B8 1C3E3B 172525 CAF1ED |
| Blue | 3B74DB DEE9FC F0F5FE 1B3F82 | 7CA8F5 24395F 1A2334 DAE7FF |
| Purple | 7C5BD0 E8E2FB F5F2FD 43298A | AB93F0 392F60 231F36 E7E0FF |
| Pink | CB4780 FAE0EB FDF1F6 7A1C4A | EF86AE 4A2739 2A1C24 FFDDE9 |

Tags have no color of their own: the tint is `hash(lowercase tag) % 8 + 1` (never Neutral), one function `kit::tag_tint`, used everywhere.

Contrast is proved in the appendix. `theme.rs` tests keep their limits (text 12, soft 7, muted 5, faint and links 4.4, tint solid on sheet 3, tint text on paper and wash 4.5) and add the surfaces `picked`, `chosen`, `selected` for all text tokens, `lane` and `lane_card`, except that `muted` and `faint` need only 4.4 there. New test: `off` has at least 3 on sheet, frame, hover, picked, selected, chosen and lane_card.

**Selected on frame** is only 1.14 (light) and 1.30 (dark). That is why a selected row also gets medium weight and `text` instead of `soft`.

**Depth.** Three levels in `lift`; shadow color black.

| Level | Used by | Light | Dark |
|---|---|---|---|
| One | selected segment, dragged slot, secondary button (edge only) | edge 1 px `line`; 0 1 2 at 6 % | edge only |
| Two | menu, popover, canvas bars, toast, dragged row | edge 1 px `line_strong`; 0 2 6 at 6 %; 0 12 32 at 14 % | edge; 0 12 36 at 60 % |
| Three | palette, dialog, details over the page | edge; 0 4 10 at 8 %; 0 28 70 at 26 % | edge; 0 30 80 at 60 % |

The sheet, board cards, tabs and chips have an edge and no shadow.

## 2. Type

Geist Regular, Medium, SemiBold; Geist Mono Regular. Sizes are points at zoom 1. `ls` = letter spacing. Replace the constructors in `ui/kit/text.rs`; `Weight` loses Display, DisplayItalic, Text, TextItalic, TextBold.

| Role (`Txt::`) | Size/line | Cut | Color | Use |
|---|---|---|---|---|
| `view` (also `day`, `page`) | 26/34, ls -0.3 | SemiBold | text | title of a view |
| `view_side` (was `view_other`) | 17/34 | Regular | faint | count or date beside it, baseline aligned, gap 10 |
| `title` (page, project title) | 32/40, ls -0.4 | SemiBold | text | written title, welcome |
| `month` (bar title) | 16/24 | SemiBold, year Regular muted | text | calendar bar |
| `item` (details title) | 18/25 | SemiBold | text | task, event, dialog title 17/24 |
| `number` | 22/30 | SemiBold | text | "13 of 21" |
| `heading` 1..4+ | 24/32, 20/28, 17/25, 15.5/25 | SemiBold | text | in a page |
| `read` | 15.5/25 | Regular | text | page text |
| `read_small` | 14/21 | Regular | soft | descriptions, project text 15.5/24 |
| `section` | 13.5/20 | SemiBold | text | group heads in lists |
| `label` (default) | 13.5/20 | Regular | text | rows, fields |
| `control` | 13/20 | Medium | text | buttons, segments, tabs |
| `detail` | 12/16 | Regular | faint | side facts, captions, sidebar group labels |
| `tick` | 11.5/14 | Medium | faint | keycaps, hours, weekday letters |
| code | 13.5/21 | Mono | text | code |
| palette input | 18/26 | Regular | text | palette |

Page text italics: there is no italic cut. Emphasis in pages is drawn with egui's slant (`TextFormat::italics`); bold with SemiBold. `hero`, `brand`, `card`, `lead`, `preview`, `empty` map to view, label medium, label medium, read_small, detail, section 16/24. The old names stay as thin deprecated functions until step L.

**Digits.** Geist's digits have different widths and egui cannot switch on its even ones, so `kit::digits(text, size, cut)` draws them: it measures the widest digit of the font once per size and cut, then sets each digit centered in a cell of that width; colon, point, space and letters keep their own width. Use it for hours, times, lengths, counts, day numbers and the timer, everywhere. Titles and written text do not use it. Numbers in columns are right aligned. The timer pill has the width of "00:00" ("0:00:00" from one hour).

## 3. Space, size, radius, motion

- Steps: 2 4 6 8 10 12 16 20 24 32 40.
- Radius: 4 keycap; 5 checkbox, chip, event, segment; 6 sidebar and menu rows; 7 buttons, fields, tabs, task rows; 8 rail button, board card, canvas card; 10 sheet, popover, message, quiet panel; 12 canvas bars; 14 palette, dialog.
- Icons 16 in rows, 18 in the rail, 14 in tabs and chips, 15 in small bars; stroke 1.6 scaled with size. Color `muted`; a chosen row's icon `text`.
- Hit area is at least 28 x 28, and 24 x 24 inside a row.
- Motion: 120 ms ease out for hover fills, menus (fade and 4 px rise), sidebar 160 ms. Pages change at once. "Move less" sets all to 0. No bouncing.

### Window

| Part | Numbers |
|---|---|
| Rail | x 0-52, whole height, on frame |
| Sidebar | 240 wide by default (config 200-360, handle on its right edge), next to the rail |
| Strip | from the sidebar to the right edge, 40 high; empty space drags the window, double click maximizes |
| Sheet | left = end of sidebar, top 40, right 8, bottom 8, radius 10, 1 px `line` |
| Side panel (details, day, page info, progress) | inside the same sheet, at the right, divided by a 1 px `line`, own 44 bar |
| Bar of a view | 44 high, padding 14 left, 10 right, gap 6; no line under it, except on a canvas. Used by Home, the calendar, a page, a canvas, a project, Journal, Search, Agents, Settings |
| Bar of a list | 56 high, padding 24 left, 14 right: title (`view`) and count in the bar itself, tools on the same center line; the row of segments or views follows 8 below, content 16 below that. Used by Tasks, Notes, Documents, Canvases, Projects, Trash. With a side panel open the panel's own bar stays 44 |

Two sheets become one: the inspector is no longer its own sheet.

Widths of side panels: task and event details 400 (min 344, max 40 % of the sheet); day 320; page info 296; project progress 320; canvas object 296.

**Narrow.** W is the width of the window.

| W | Change |
|---|---|
| >= 1000 | all as drawn |
| 760-999 | sidebar and side panel not both open beside the page: opening one hides the other. A side panel stands beside the page only when 560 stay for the page; else it lies over the sheet at the right, level three, with scrim 0 and Escape to close |
| 560-759 | sidebar hidden by default; opened, it lies over the page from x 52, 280 wide, level three; closes after a choice. One tab shown plus "N more" (menu of tabs). Timer pill without its title. See `today-760` |
| < 560 | rail hidden too. The mark at the left of the strip opens rail and sidebar together over the page. Sheet runs to all edges, radius 10 only on top. Main button keeps only its icon. Task rows 44 high in two lines: title, then project, length, flag; the day or time stands alone at the right. See `today-480` |
| 320 x 240 | palette, capture and shortcuts fit; views scroll |

`app.rs` constants: `RAIL 52`, `STRIP 40`, `EDGE 8`, `BAR 44`, `LIST_BAR 56`, `NARROW 760`, `TINY 560`, `BESIDE 560`.

## 4. Shared parts

Pictures: `mock/parts-*.png`. All in `ui/kit/` or `ui/parts.rs`; views draw none of these themselves.

**Focus.** 2 px accent ring. Buttons, boxes, chips: 2 px outside the control. Rows and fields: inside, on the edge. Only when the keyboard was used last (as now).

**Buttons** (`Btn`). 28 high, padding 11, radius 7, icon 14, gap 6, `control`. Large 36, padding 18, 14 pt. Small 24, padding 9, 12.5.
- `primary`: accent, on_accent; hover: 6 % toward black (light) or white (dark); press 12 %. Disabled: 45 % opacity, no pointer.
- `secondary`: raised, 1 px line_strong; hover fill hover.
- `plain`: no fill, muted icon, soft text; hover fill hover.
- `word`: plain, 24 high, for the right end of a group head ("Move to today", "All tasks"). Its text ends on the text edge of the rows; the 8 of padding reaches past it. In a message the word is `text`.
- `danger`: Red paper and Red text.
- `icon`: 28 x 28, icon 16 muted; hover fill; on = selected fill, text icon. Needs a spoken name and a tooltip.
- Split of steps: `< Today >` is one secondary box with three hit areas.

**Segments.** 28 high, track radius 7, 2 px inset; part 24 high radius 5, padding 10; on = seg_on, level one, text medium; off = muted. Left and right arrow move. Role radio.

**Tab words** (saved views, notes): like plain buttons; on = picked fill, medium.

**Checkbox.** 17, radius 5, 1.5 px box_line, sheet fill. Hover: border muted, faint check at 35 %. Done: good_fill, check 12. Small 13, radius 4 (in blocks, chips); 15, radius 4 on cards of the week.

**Done tasks** are `faint` and struck in every list, board, week, calendar, card on a canvas and in the steps of a task. Boxes inside the text of a page are ticked but their words stay as they are.

**More controls.** A choice in a filter uses `text` as fill instead of green. **Radio** 16: 1.5 px box_line; on = 5 px accent ring. **Switch** 34 x 20, knob 16; off = toggle_off with a FFFFFF knob; on = accent with an on_accent knob (white in light, dark in dark).

**Chips.** `tag`: 20 high, radius 5, padding 7, 12 medium, tint paper and tint text. `property`: 28 high, radius 7, padding 9, 13, 1 px line_strong, icon 14 muted. Not set: 1 px dashed line_strong (3 on, 3 off), faint icon and word, the word being the name of the field ("Due", "Tags"). Click opens the menu of that field; while it is open the chip has picked fill and the same line_strong outline, no accent. Delete or Backspace while focused clears it. In details only the fields of the groups are shown; order in section 7.

**Keycap** 18 high, min 18, radius 4, picked fill, `tick`.

**Rows in the sidebar.** 30 high, inset 4 from the sidebar edges, radius 6, padding 8, icon 16, gap 8, soft text; count at the right, `detail`. Hover: hover fill, the count is replaced by "More" (and "New" on groups). Chosen: selected fill, medium, text, its icon `text` unless the thing has a tint. Group label: 28 high, margin top 14, `detail`, chevron 11 behind the word, "+" at the right where adding makes sense; click folds, kept in state `sidebar.folded`.

**Task row** (`TaskRow`). Height by setting: Compact 30, Normal 34, Roomy 40. Radius 7, padding 10, gap 10. One order at every width: checkbox; title (one line, cut with an ellipsis); steps, note mark, repeat mark (faint, 14 px); space; flag 14 (High red, Medium yellow, Low blue; filled); project dot 8 radius 3 and name (column 102, left aligned, name cut); day or time; length (column 50, right aligned, `detail`). Under 560: section 3.
 - **Day column**, `detail` medium in soft, right aligned: 48 wide, 64 with the 12-hour clock, 92 on the overview of a project ("Today, 11:30", the button "Pick a day"). `kit::short_day` gives: "Today"; a weekday of three letters from six days ago to six days ahead; else "24 Nov". In a list that is one day it shows the hour. A late day stands here too, in danger with a 6 px Red dot before it; there is no second late mark.
 - **Steps**: a 12 px ring in faint (track at 32 %, share from the top) and "2/5". No arrow.
 - Hover: hover fill; at the right "Plan" (calendar), "Start the timer" (play), "More" appear over the time and length columns on a hover-colored ground.
 - Current: picked. Several picked: picked, and the bar of actions.
 - Done: title faint and struck, box green; the row stays where it is until the view is left or 2 s after the last tick, then it goes to Done. (Rows do not jump: `tasks/tests.rs:304`.)
 - Accessible: "Water the seedlings, Garden plan, today at 19:30, 5 minutes, not done".

**Group head in a list.** 32 high, margin top 14; `section`, count `detail`, chevron on hover, at the right a `word` or a summary.

**Add row.** Same grid as a task row: plus 17, faint words, keycap N. Click or N turns it into a field in place with the chips of what was understood below it (`parts/quick.rs`). Enter adds and stays; Escape closes.

**Event row.** 30 high: bar 3 x 14 in the tint, time (column 40, muted), title medium, place `detail`, at the right "Open link".

**Fields** in forms. 32 high, radius 7, sunk, 1 px `off`, padding 9. Focus: 2 px accent. Error: 1.5 px Red solid and a `danger` line 12/16 below. Placeholders faint. A title that is edited in place has no box, only the caret. **At the top of a menu or popover** a field has no box and no ring either: 34 high, padding 12, 13.5, a 1 px line below over the whole width; the caret (1.5 px, `text`) shows the focus.

**Menu** (`kit::menu`, one component for all menus, with keys). Popover radius 10, level two, padding 5 vertical; row 30, inset 5, radius 6, padding 8, icon 16 muted, gap 9; shortcut or chevron at the right, `detail`; dividers 1 px with 5 above and below; group label 12 faint. Up, Down, Home, End, Enter, Escape, Right and Left for a deeper menu, typing letters jumps. Highlight = chosen. More than 8 choices get a field at the top that filters. Width 200-300. The dangerous row stands last, after a divider, in danger color.

**Color menu.** Nine rows, 12 px swatch radius 4, name, check, keycap 1-9; the number picks at once. In a canvas bar: a row of 16 px swatches, radius 5, gap 12; the chosen one has a 2 px sheet gap and 1.5 px text ring.

**Icon menu.** Color row on top, then a grid of 8 columns, 32 px cells, the drawn icons: home, bulb, sun, moon, star, flag, bell, clock, calendar, tasks, notes, documents, canvas, projects, cards, sticky, image, globe, lock, link, tag, user, database, code, table, slides, mindmap, pen, palette, timer, journal, archive. Last row "No icon".

**Date menu** (`kit/date.rs`; picture `task-details`). 252 wide. Field on top: typed text ("fri 3pm", "in 2 weeks", "12 may 14:00 30m"). Under it up to three readings; Enter takes the first. Then the month: head 32, weekday letters none, days 26 high; today = accent fill 24 x 22 radius 5; chosen = 1.5 px `text` outline; arrows move by day and week, PageUp and PageDown by month, once the field is left with Down. Then rows: Today, Tomorrow, Next week (only while the field is empty; they take the place of the readings), This evening (planned day only), Someday (planned day only), No day.

**Length menu.** 5, 10, 15, 25, 30, 45 min, 1 h, 1 h 30, 2 h, 3 h; field on top reads "50", "50m", "1h20", "1.5h".

**Dialog.** 420 wide (min 320, 16 to the window's edge), radius 14, level three, padding 20 22 18; title 17/24, text muted 13.5/21, buttons at the right: Cancel secondary, then the action (primary or danger). Enter does the action unless it is dangerous; then focus starts on Cancel.

**Message** (`toast.rs`). Bottom center of the sheet, 16 above its edge, 44 high, radius 10, level two, icon 16, one line, up to two words that act, close. Stays 6 s, longer under the pointer; at most 3, newest at the bottom. `Toasts::ask(text, [(label, Cmd); 1..=2], on_close: Option<Cmd>)` makes one that waits for an answer; `offer` stays for one word. (`Toast.actions` holds a list already.) Under 480 of width the words go on a second line.

**Tooltip.** After 500 ms (at once when another was just open): tip fill, radius 6, 26 high, padding 8, 12.5 in tip_text; the shortcut follows at 70 %.

**Empty state.** Centered in its room: icon 24 faint, 10, title 16/24 SemiBold, one muted sentence of at most 60 characters, 14, one secondary button. No picture, no sun. When a filter hides everything: "Nothing fits these filters" and "Clear the filters".

**Progress ring.** 14: 2.4 px stroke, track at 28 % of the tint, share in the tint from the top, clockwise. Later projects: dotted ring. Accessible: "13 of 21 done".

**Small month** (`kit/month.rs`). 216 x 196: head 28 (month SemiBold 13, arrows), letters `tick`, 6 rows of 24. Today: accent fill 20 x 18 radius 5. The visible range in the calendar, or the current week: a selected band radius 6. Up to two 3 px dots in tints of events. Days outside: `faint`. Click: in the sidebar of Home it shows Home on that day; in the sidebar of the calendar it moves the calendar.

**Drag.** After 4 px: the row at 45 % in its place, a copy at the pointer with level two (width at most 220), drop place 1.5 px dashed accent on accent_wash. Escape cancels. Every drag has a menu path too (Plan, State, Move to folder...).

One payload for the whole app, `kit::drag` (F1): `enum Dragged { Tasks(Vec<Id>), Page(Id), Canvas(Id), Event { id: Id, key: Date } }`; `begin(ui, response, dragged, title)`, `hovering(ui, rect) -> Option<Dragged>`, `take_drop(ui, rect) -> Option<Dragged>`, `paint_copy(ctx)` (called once by `app.rs`). It sits on egui's own `DragAndDrop`, so kit needs no `Shell`. Lists, sidebar and boards only call these. The calendar keeps `Load` for what happens inside its grid (stretching, copying, new time) and turns a `Dragged` that comes in into a `Load`; `Calendar::grab_task` goes.

## 5. Rail, sidebar, strip

### Rail (new `ui/rail.rs`)
From y 40: mark (y 11, not a control from 560 up); buttons 34 x 34 radius 8, 4 apart, centered in 52: Home (`home`, a plain house), Calendar, Tasks, Notes, Documents, Canvases, Projects; divider 20 wide; "Search or run a command" (search); "New" (plus). At the foot: Agents, Trash, Settings. Current: selected fill, icon accent with its closed shapes filled at 16 %. The full sun stands only for Today, the half sun only for the mark and the now line. Tooltip at the right with the shortcut. Under 640 high the foot scrolls with the rest.
- "New" opens a menu: Task, Event, Note, Document, Canvas, Project, divider, Quick capture, each with its shortcut.
- Agents shows a 6 px `agent` dot when an agent did something since the view was open last.
- Click goes in the current tab; Ctrl+click and middle click open a new tab.
- Names: exactly the labels of `Section`, plus "Agents".

### Sidebar (`ui/sidebar.rs`)
Head 40: title (13.5 SemiBold), "New" where the mode has one main thing (named "New note", "New document", "New canvas", "New project"), "Hide the sidebar". When hidden, "Show the sidebar" stands first in the strip.

| Mode | Content, top to bottom |
|---|---|
| Home; Search and Trash keep the last mode | title = workspace name (menu: Open another folder, Show the folder, Settings). Today, Inbox, Upcoming, Journal. **Favorites**. **Projects** (active; ring and open count). At the foot the small month when the height is >= 700 |
| Calendar | small month; divider; Add a task (field look, sheet fill); **Late**, **Carried over**, **No day yet** (rows 32: late day, length and project dot at the right; a late row leaves out the length; drag to a day or hour); foot: "Drag a task to a day or an hour." |
| Tasks | Today, Inbox, Upcoming, Someday, All tasks, Completed; **Projects**; **Tags** (by count, at most 12, then "All tags") |
| Notes | All notes, Journal, Pinned; then notes by the day they changed (Today, Yesterday, Last week, month names), newest first, at most 60, then "All notes" |
| Documents | All documents, Pinned; **Folders** as a tree (indent 16, chevron, folder icon; documents inside; drag to move); **Recent** (5) |
| Canvases | All canvases; by day changed; object count |
| Projects | All projects; **Active**; **Later**; Archived (folded) |
| Settings | the sections |
| Agents | Everything they did, Connect a program; **With access** (letter tile 16 radius 5, name, count of steps) |

Every thing in the sidebar has "More" and a context menu: Open in a new tab, Add to favorites / Remove from favorites, Rename, Icon, Move to the trash (as far as they fit the kind).

**Favorites.** `ws.state("favorites")`: list of `Ref`, order by drag. Tasks, pages, canvases, projects. On first run with this version the list is filled with the pinned pages; "Pin to the sidebar" keeps its name for pages and sets both `pinned` and the favorite. Things in the trash are skipped, not removed.

### Routes (`ui/route.rs`, made whole in F3)
Everything the sidebar, the strip and Back can go to is a route of its own:

```rust
enum Route {
    Home(Option<Date>),            // None = today
    Journal(Option<Date>),
    Calendar,                      // day, span and zoom stay in the view
    Tasks(TaskView),               // + TaskView::Someday
    Shelf(Shelf, Place),           // Place = All | Pinned | Folder(String) | View(String)
    Page(Id), Canvases, Canvas(Id),
    Projects, Project(Id, ProjectTab), // Overview | Tasks | Calendar | Pages | Canvases
    Search, Trash,
    Agents(AgentPlace),            // Everything | Connect | One(String)
    Settings(Part),                // General | Appearance | CalendarAndTasks | Canvas | Agents | Data | Shortcuts | About
}
```
- `Section::route` gives the first place of each. The shelf's own state value `folder` goes: it is read once into the route of the first tab and not written again.
- In JSON a route is `{"at": "shelf", "shelf": "documents", "folder": "Spring cards"}`: `at` in lower case, the rest by name, dates as "2026-11-18". `Route::read(&Value) -> Option<Route>` accepts missing and unknown fields; an unknown `at` or a thing that is gone gives None, and the tab becomes Home.
- Test: every variant goes out and comes back the same; two folders, two project tabs, two parts of Settings are different tabs, and Back moves between them.

### Strip with tabs (new `ui/tabs.rs`)
Back, Forward (28, disabled 45 %), tabs, "New tab" (+), space, focus timer, window buttons. Tab: 28 high, radius 7, padding 10, icon 14 (with the thing's icon and tint), title cut at 200; active: sheet fill, 1 px line, medium, close 12; inactive: close on hover instead of the icon.
- State per tab: route, back and forward lists, scroll offset per route (last 20), layout choices stay with the view, not the tab.
- When they do not fit, tabs shrink to 96, then the rest goes in a menu "N more".
- Click, middle click closes, drag to order, context menu: Close, Close others, Open the closed tab again. A new tab opens Home with the palette open.
- Opening a thing that is already open in another tab goes to that tab only from the palette and only when its row says "Open now"; elsewhere it opens in the current tab.
- Closing the last tab leaves one tab on Home. Deleting a thing sends its tabs to the list it belonged to.
- Saved in `ws.state("tabs")` as `{tabs: [{route, title}], active}`; back lists are not saved. Tabs always come back. With the setting "Start where I left off" (`resume`) on, the active one is shown; with it off the app starts on the first Home tab, or on a new one placed first. The older key `open` is read once when `tabs` is missing and no longer written.
- Setting "Show tabs" off (`Config.show_tabs: bool`, default true): the strip shows the breadcrumb of the page instead, and "open in a new tab" is not offered.
- Accessible: role tab, name = title, "Close Studio wall".

`Shell` keeps `route`, `back`, `forward` as the values of the active tab so that views do not change; `tabs.rs` swaps them. New `Cmd`: `OpenTab(Route)`, `CloseTab`, `NextTab`, `PrevTab`, `ReopenTab`.

### Focus timer pill
28 high, radius 14, sheet fill, 1 px line_strong: `text` dot 8, title cut at 140, time `MM:SS` (H:MM from one hour), pause button 20. Click on the title opens the task. Behavior in section 8.

### Shortcuts added (none clashes; the test in `commands.rs` proves it)
Ctrl+W Close tab; Ctrl+Tab and Ctrl+Shift+Tab next and previous; Ctrl+Shift+T Open the closed tab again; Ctrl+J Journal of today; Ctrl+Shift+Enter Start or stop the timer (the current or first task of the view). In lists, when nothing is typed in: N add, arrows move, Shift+arrows pick, Enter opens, Space ticks, D plan a day, T plan it for today, E this evening, L length, P project, S state, 1 High, 2 Medium, 3 Low, 0 no priority (as now, and as `!1` in quick text), Delete trash, F2 rename. In the calendar: D, W, M, A switch the view, T today. A single key acts only if no field has the keyboard and no menu is open, and it goes to the part that has the keyboard: in the task list of the calendar's sidebar D plans the task; in the grid, or when nothing has the keyboard, it shows the day.

## 6. Places

### Home = Today (`mock/today`, `today-480`, `today-760`)
`Route::Home(None)` is the one Today page. `Route::Tasks(Today)` opens it, unless it is narrowed to a project or tag.

Bar: previous day, "Today" (goes back to today), next day; right: Display (menu: Show events, Show done, Show the day, Group by project; kept in state), "New task" primary.

**Another day** (`Home(Some(day))`): the same page for that day. Groups: **Planned** (`start` is that day), **Evening**, **Due** (only `due` is that day), **Done**. There is no Late. The add row plans for that day. Free time is shown for today and later. A past day shows Done first, then **Left open** with the word "Move to today".

Column 680 wide, centered in what the day panel leaves, padding 24 at least.
1. Weekday and date (`view`, `view_side`). Under it one muted sentence: "7 to do, 3 h 25 min planned. The last one ends at 20:00." Parts without data are left out. Nothing at all: "Nothing planned."
2. Events of the day that are not over: quiet panel, sunk, radius 9, padding 6 4, event rows. The one that runs: `text` medium "Now, until 11:30"; the next within an hour: "in 25 min". "Open link" when a link is found. More than 5: "3 more" opens the calendar.
3. Add row.
4. Groups: **Late** (word "Move to today"), **Today**, **This evening**, **Done today** (folded). Order: with an hour first by hour, then High to None, then by age. Dragging a row onto a head changes the group.
5. Hairline, then Journal: icon, "Journal", first line of today's entry or "Write a few lines about today".

Day panel, 320, from a sheet width of 980 (else "Show the day" (clock) in the bar opens it over): head 44 "Day", "2 h 15 m free", zoom minus and plus; grid with gutter 54, hours 48; blocks and events exactly as in the calendar; tasks can be dropped; all-day events as 22 high chips under the head.

New workspace: three rows instead of groups: "Write your first task", "Bring your notes" (import), "Look at the example" (when it was not taken). They go when any task, page or event exists.

### Tasks (`tasks-board`, `week-plan`, `tasks-matrix`, `task-details`)
Bar of a list (section 3): title and count at the left; search in this list, More (Show done, Export, Select all), "New task". Below it the row: segments List, Board, Week, Matrix (icons 14); right: Filter, Group. Layout, filter and grouping are kept per scope in state `tasks.look.<scope>`. Under 700 of sheet width the segments show icons only.

Scopes: Today (to Home), Inbox (no day, no project, not someday), Upcoming (a day after today), Someday, All tasks (all open but Someday), Completed, a project, a tag. Completed has only List, grouped by day done. Someday has only List and Board by project.

**Filter** menu: Project, Tag, Priority, State, Length (none, up to 15 min, up to 1 h, longer), Has a due day. Active filters become chips under the row, each with a close, and "Clear".

**List.** Column = the sheet minus 24 each side, at most 1100. Group: Day (Late, Carried over, Today, Tomorrow, This week, Next week, Later, No day), Project, Priority, State, Tag, None. Upcoming always by day, each day head with its planned total and its events as event rows (Display option).

**Board.** Group: State (default), Priority, Project. Column 264 (min 240), gap 12, radius 10, all on the same neutral `lane`, padding 8. Head 24: dot 8 radius 3 in the tint (To do Neutral, Doing Blue, Waiting Yellow, Done Green; priority Neutral, Blue, Yellow, Red; project its tint), name in `section`, count and total length in `detail`; no chip. Cards: lane_card, radius 8, 1 px lane_edge, padding 9 11, gap 8: box and title (two lines at most), then project, steps, flag, day. "New" at the foot in muted adds with that value; Done has none. Color stays in the dots and flags only. The board scrolls sideways, each column on its own. Dropping sets the field; to Done ticks; out of Done unticks. Order in a column is as in lists. Columns show 50 cards, then "20 more"; Done shows those of this week. Arrows move between cards (the card with the keyboard has the ring, as in the picture), Ctrl+Left and Right move the card.

**Week.** Row also has `< This week >` and "13 h planned, 6 h 20 done". First column "No day" 176 wide with its padding, then Mon to Fri equal (min 136), last column Saturday over Sunday; hairlines between; weekend fill. Sunday first moves the pair to the left. Head: "Mon 16", today in the accent box; planned total at the right; a load bar 4 px: planned minutes divided by the free minutes of the day (`day_starts` to `day_ends` minus events); past days `off`, today and later `text`, over 100 % Red solid and danger text. Then events as lines: bar, title first in `soft` 12, the hour right aligned in `detail`; the hour goes when the column is under 150, and is in the tooltip. Then cards: raised, radius 8, padding 8, box 15, text 8 after it, title 13/17, at most two lines, then an ellipsis; below it project dot, length, and hour or late day. Dropping sets the planned day and keeps the hour. The columns need 176 + 6 x 136 + 48 = 1040: under 1040 of sheet width the days scroll sideways and start at today, "No day" stays fixed at the left; under 700 "No day" becomes a fold above.

**Matrix.** Two by two, gap 12, line outline, radius 10. A box is as high as its content, at least 240, and the two of a row are equal; at most 8 rows, then "13 more". Name in `section` in the tint's text color. Important = priority High; the High flag is not drawn in the two important boxes, because the box says it. Soon = due within 2 days, or planned today, or late. "Do now" (Red), "Plan a day for it" (Blue), "Quick ones" (Yellow), "Later or never" (Neutral). Rows 32 with flag, project dot and day. Dropping: into an important box sets High; out of it sets Medium when it was High; into a soon box plans it for today if it is not soon; out of a soon box clears the planned day only, and when a due day keeps it soon the message says "It stays here: it is due on Friday". Under 760 one below the other.

**Several picked**: bar at the bottom center, level two, radius 12, 44 high: "3 tasks", Plan, Project, State, Length, Done, More, close.

**Details** (side panel 400). Bar: breadcrumb `detail`, Add to favorites, More, Close the inspector. Then box and title 18/25 (edited in place). Property chips wrapped, in this order: Project, State, Start (shown word "Planned", accessible group name stays "Start"), length, Priority, Due (group "Date"), tags. Timer line: 40 high, sunk, radius 8: dot, "24:10", "of 45 min", bar 4 px in `text`, Pause, Stop; when it does not run: "Start the timer" and "1 h 20 worked". Description (Markdown, plain field). **Steps** "2 of 5", rows 30. **Linked**, "Link something". Foot `detail`: made when and from where. More: Duplicate, Make an event of it, Turn into a page, Copy as text, Move to the trash.

### Calendar (`calendar-week`, `calendar-month`, `calendar-agenda`, `event-entry`)
Bar: "November" and year, "Week 47" chip; right: Day, Week, Month, Agenda; `< Today >`; "Calendar options" (more: Show the weekend, Second time zone, Import, Export); "New event" primary. Below 860 of width the views become a menu.

**Day and week.** Gutter 56 (`tick`, right aligned, 10 before the grid); with a second zone 96, two columns with zone abbreviations in the head, the second faint. Day head 32: "Mon 16", today accent box around the number. All-day row 30 per line, label "All day", folds after 3 ("2 more"). Hours 48 high, 24 to 96 with Ctrl+wheel or +/-; first view starts at `day_starts`. Lines `line` for hours, none for halves, column lines `line`, weekend fill. Snap 15 min, with Shift 5.
- **Event**: 3 px from the column's left, 8 from the right; radius 5; paper; bar 3 wide inset 3 in solid; title 12/16 medium in tint text; second line "10:30 to 11:30, Kanaal 12" from 38 high; lower: time follows the title in one line. Over: wash. A new event is Blue, or has the tint of its project; Neutral is used only when chosen (stored events keep their color). Repeating: a 11 px repeat mark at the right. Next to each other when they overlap (`layout.rs` as now), 2 apart.
- **Time block** (a task with an hour): sheet fill, 1 px line_strong outline, radius 5, the same 3 px bar as events in the project's tint (else Neutral), then the 13 px box and the title in `text`; length below from 38 high. Done: wash fill, no outline, title faint and struck. The box ticks. Click opens the task. Entries in the month and the day panel follow the same rule.
- **Task of a day without hour**: in the all-day row: small box and title. A due day that is not the planned day: flag and title there.
- **Now**: 1.5 px accent line over today's column, 1 px line_strong over the others; half sun radius 5 at its left; time in the gutter in accent_text SemiBold. On empty ground the line is at full strength; over a block it is drawn on top of it at 45 %, but it stops where the words of the block are and goes on 6 after their end, so that a running event never looks struck out (struck means done). An hour label nearer than 18 px to the time of now is not drawn.
- **Make**: drag on empty ground, or double click (1 h), opens the quick entry (`event-entry`), a popover 320 beside the new block: title 15 without a box, segments Event | Task over the whole width, rows of 32 for day, hours with the length at the right, place or link, project with the color; foot: "More" (opens the details), Cancel, Save (Enter). For a task the place row is left out. While it is open its Save is the filled button and "New event" is secondary. The block being made has a 1.5 px outline in its tint. If the popover does not fit at the right it opens at the left, under 760 at the bottom of the sheet.
- **Change**: drag moves, the lower edge (6 px) changes the length, Ctrl+drag copies, Alt+Up and Down 15 min, Alt+Shift changes the length, Delete, Ctrl+D. Drop place shows the hours and the length.
- **Dropping a task** from the sidebar or Today sets planned day and hour; length stays, or when there is none becomes what fits until the next event, at most 60. It stays a task and no event is made. The context menu of a task has "Make an event of it", which makes the linked event that dragging makes today. Linked events of old workspaces are shown as before.
- Context menu of an event: Open, Open link, Color (1-9), Duplicate, Make a task, Delete.

**Month.** Weekday row 28; six or five rows of equal height filling the sheet; number 22 high at the left, today accent box, first of a month with its name; entries 20 high, 3 apart; time at the right at 80 %; what does not fit: "3 more" opens a popover with the day. Events over several days are one bar over the cells. Drag moves days. Under 700 wide: only dots, and the list of the chosen day below.

**Agenda** (`calendar-agenda`). Column 680; day heads 34 with a line below ("18" in the accent box and "Today", "Wednesday"; else "Tomorrow", "Friday"); event rows 34: bar, "10:30 to 11:30" (column 104), title medium, place, "Open link"; task rows in the same grid: hour, box, title, project, length. Over: title faint. Days without anything are left out; loads 30 days more at the end.

**Event details**: 400, as the task details: title, chips for Starts, Ends, Repeat, Color, Project, Reminder; place, "Open link", zone, description, links. Group names Starts, Ends, Repeat stay.

### Notes and Documents (`notes-table`, `gallery`)
Bar of a list with title and count; "New note" or "New document". Below it tab words: All, Pinned, saved views, "+" ("Save this view": name; keeps filter, sort, group, columns; state `shelf.views.<notes|documents>`). Right: Filter, sort by, segments Table | Gallery.

**Table.** Head 32: icon 14 and word muted; line below. Columns: Name (fills), Project 160, Tags 190, Changed 120, Words 90 right aligned; also Made, Folder, Date (off at first). Rows 36, line below, padding 10: icon, title medium, first line `detail`. Group heads 44. Click on a head opens its menu: filter field with the values (Project, Tags, Folder), Sort A to Z, Sort Z to A, Group, Hide this column. The head whose menu is open is picked. An arrow shows the sort. Under 760: Name and Changed; under 480: Name only. Right click, several picked and folder drag as now. Row role: row with cells.

**Gallery** (`gallery`). Cards min 220, at most 280, gap 16, 196 high, radius 8, padding 14: icon, title 14 medium; then the first blocks of the page drawn small at 12.5/18 in muted: headings SemiBold in text, boxes 10, bullets, rows of a table with their lines, a picture; fading out at the end; foot `detail`: day, project dot and name. A page with a tint (from its icon) has the tint's wash as fill, a 1 px edge in the tint's paper color and its icon in solid; a page without one has raised fill and a line edge. No thick colored borders. Folders stand above as cards 40 high with their count.

Documents: folders first as rows with count; breadcrumb in the bar when inside one.

### Page (`page`)
Bar with breadcrumb (Documents / Spring cards / **Print notes**), "Saved" `detail` (fades after 2 s; "Not saved" in danger stays), Add to favorites, Find in the page, Inspector, More.
Column 700 ("Wide": sheet minus 120, at most 1100), padding 40 at least (20 under 560). Top 26: icon tile 40 radius 9 in tint paper with the icon 20 (only when set; on hover over the title "Add an icon"); title 32/40; property chips: Project, Tags, "2 of 4 done" when there are boxes (jumps to the first open), Date (for a note of a day); then 22; text.
Text 15.5/25, paragraphs 10 apart; H1 24, H2 20/28 (28 before, 6 after), H3 17/25; boxes 17 with gap 10, line 30; bullets 5 px muted, indent 22; quote: 3 px line_strong bar, 14 inset, soft; code: sunk radius 8 padding 12; tables: head 32 muted 13, rows 36, only horizontal lines; links accent_text with a 1 px underline at 40 %; `[[links]]` with their kind's icon is not drawn, same look as links; images radius 8.
Handles at the left on hover: "+" and grip, 24, faint.
- **Slash menu**: 300 wide; rows 46 with a drawn preview 44 x 34 (rectangles and lines only), name, one line of help; groups Text, Lists, More, Insert; typing filters by name and words; Enter, arrows.
- **`[[` menu**: rows 30 with the kind's icon, matched letters SemiBold (`Hit.title_marks`), folder or project at the right; last row "Make the note: ...".
- **Selection bar**: 36 high, radius 10, level two: Bold, Italic, Strike, Code, Highlight, Link, Turn into, Make a task.
- **Panel** 296 with segments **Page** (On this page: outline with a 2 px `text` mark at the current head; Tasks from here; About: Changed, Made, Words, File), **Linked** (Linked from, with the sentence; Links to; Not linked yet: pages that name this title), **History**.
- **History** (section 8.10, `page-history`): list of versions; choosing one shows the page read only with its differences to the version before; "Restore this one", "Copy"; Escape goes back to writing.

### Journal
`journal`. A place in Notes and Home; column 700. Bar: breadcrumb, "Saved", `< Today >`, month menu, More. Then the week strip: seven days 44 x 44, radius 8, with letter and number, today's number in the accent box, chosen day selected, a 3 px dot where something was written, days to come faint. Title 32/40 "Wednesday" with the date beside it, 20, faint. Below the page itself (same editor, no title field, placeholder "What was today like?"). Under it a hairline and three quiet folds: Done on this day, Events, Pages changed. The file is made at the first letter typed, never by looking.

### Canvases and canvas (`canvas`)
List: title, count, segments Gallery | Table as in Notes; cards 260 x 190 with the drawn picture on `board`, name, day, count.
Canvas: bar 44 with a line under it: breadcrumb, "24 objects", Add to favorites, search, Inspector, More. Ground `board`, dots 1.5 px every 20 (fading out below 50 %).
- Frame: a new one is Neutral: wash fill and 1 px line_strong edge; it takes a tint only when one is chosen, then the edge is the tint at 45 %. Radius 10; its name is a chip above the top left, 8 up, 22 high, paper and tint text, 12.5 medium.
- Card: raised, radius 8, 1 px line_strong, no shadow; icon 16 in the tint, title 14 medium, text 13/19 soft. **Sticky**: a new one is Yellow; paper, radius 4, tint text 14 medium, no fold; as high as its text, at least 72 (a size set by hand is kept); inside a frame of the same tint it gets a 1 px edge in the solid tint at 35 %. **Text**: `board` ground with 4 padding (the wash of the frame when it stands in one), so that the dots stop behind it. **Connector**: 1.5 px `off`; it ends 2 px before the box of the object, never in empty space, with an arrow 9 where one is set; drawn over frames and under cards. Picture as it is.
- These are defaults and drawing only. Stored colors and sizes do not change, and `core/canvas/svg.rs` draws the same.
- Chosen: 2 px accent, four square handles 8, sheet fill, 1.5 accent. Others chosen: 1.5 accent.
- By an agent, while it works: 2 px `agent` outline and a chip with its name; then it fades in 4 s.
- Object bar: 44 high, radius 12, 12 above the choice (below when there is no room): swatches, align, connector kind, More.
- Dock, bottom center, 14 above the edge: 44, radius 12, tools 36 radius 8: Select, Hand, divider, Card, Note, Text, Shape, Frame, divider, Connector, Pen, Mind map, Image, divider, More. The tool in use: `text` fill with sheet icon. Undo and Redo bottom left, zoom and small map bottom right, same look. Under 900 the three share one row by hiding the tools from Connector on under More; bars never cover each other.
- Panel 296 for the object: name, color, size, links.

### Projects and project (`project`)
List (`projects`): bar of a list; table with rows 44: ring, icon and name, description `detail`; Done (bar 4 in the tint and "62 %"); Target; Open; Changed; groups Active, Later, Archived (folded). Under 760: name, Done, Open.
Project: bar with segments Overview, Tasks 8, Calendar, Pages 5, Canvases 2; favorite; Inspector; More; "New" (menu: Task, Event, Note, Document, Canvas, all in this project).
Overview, column 660: icon tile 40, title 32/40, description 15.5/24 soft (edited in place). Chips Status, Target, length left only while the Progress panel is closed; the panel says the same. **Next** with count and the word "All tasks": at most 6 rows, those without a day show the button "Pick a day" (small secondary) in the day column (92); add row. **Pages and canvases**: at most 6, last changed first.
Panel "Progress", 320: "13 of 21 tasks done", bar 6 px, "8 left, 6 h 10 of them planned."; facts (rows 30): Status, Target, Worked, Color; **Coming up** (3 events); **What happened**: newest first, dots with a 1 px line, 8 entries, "More".
Tasks tab = the Tasks view in the scope of the project with all layouts. Calendar tab = month with only what belongs to the project. Pages and Canvases = the tables in that scope.

### Search
`search`. Column 760. Field 40 high with icon; tab words with counts: All, Tasks, Events, Notes, Documents, Canvases, Projects; then groups of results, at most 5 each and "Show all 17": icon or box, title with SemiBold matches, one line of text with the matches on `selection`, "project, day" at the right in `detail`. Empty field: recent searches. Name of the field stays.

### Palette (`palette`)
680 wide (window minus 32 at least), top 120 (12 % of the height, at least 16), radius 14, level three, scrim. Input 58, 18 pt, Esc keycap. Rows 38: icon 16, title with matches SemiBold, side text `detail`. Groups: **Open** (things and places), **Do** (commands, and what can be done with the first result), **Add** (Task: words, Note: words, Event: words when a time is understood). At most 8 / 5 / 3. Empty input: recent things, then the commands for the current page.
Keys: Up, Down, Enter; Ctrl+Enter opens in a new tab; Shift+Enter adds the task; Tab narrows to a kind (chip in the input: Tasks, Events, Notes, Documents, Canvases, Projects, Commands), Backspace removes it; Alt+Enter goes to Search with the words. Footer 38. The preview pane goes; below 480 high the footer goes too.

### Agents (new place `Route::Agents`; the part in Settings links to it)
Column 760. "Everything they did". Head right: More, "Turn off for now" (secondary) or "Turn on" (primary). Runs grouped by day. A run = steps of one agent, less than 10 minutes apart. Row 50: letter tile 22 radius 6 in the tint, name medium, summary, "5 steps" with chevron, time, "Undo" (small secondary, 54 wide; "Undone" faint). "Undo" stands only where at least one step can still be taken back. The sentence under the title: "What they did is kept on this computer. Steps that can still be taken back have Undo." Open: timeline with 7 px dots, rows 28: verb, icon and name of the thing (opens it), time. Undo of a run = `Cmd::TakeBackAgent` with all steps that can still be undone; when some cannot, the message says "3 of 5 steps were undone. Print notes changed since." Steps that failed: danger dot and words. An agent's page: what it may do (switches as now), its runs, "Take away access". Connect a program: the present guide.
Off and never used: empty state with "Turn on".

### Settings (`settings`)
Sections in the sidebar: General, Appearance, Calendar and tasks, Canvas, Agents, Data, Shortcuts, About. Column 680, title `view`, one muted sentence, rows of at least 58 with a line below: name medium, help 13 muted, control at the right. New rows: Appearance: three pictures 206 x 118 (System, Light, Dark; drawn with shapes), Row height, Width of the text, Show tabs. Calendar and tasks: Day starts, Day ends, Second time zone, Length for a task without one (none), Timer: rest after 25, 50 min or never. Data: Keep versions of pages for 30, 90, 365 days; size of the history; "Empty the history". Shortcuts: searchable list. Below 760 the sections stand as a menu above.

### Trash
Table: name with kind icon, Kind, From, Deleted; "Put back" on hover; "Empty the trash" (danger) in the bar. Several picked as now. Empty: "The trash is empty", "Deleted things wait here for 30 days."

### Welcome (`welcome`)
Whole window, sheet fill, no rail. Column 480, top 190 or centered when lower. Mark 52, title 32/40, text, "Where to keep it" with "Change", Look, "Start empty" (primary), "Look at an example" (secondary). Names stay. `start.rs` (folder cannot be opened) has the same column.

### Quick capture and sheets
Capture: 560 wide, palette look; segments Task | Event | Note; field 18 pt; understood facts as property chips; Enter saves. Its height does not change while typing (test).
Shortcuts sheet: dialog 720, two columns, rows 28, field on top.
Reminder: a message that waits, with "Open" and "In 10 minutes". The second sends `Cmd::RemindAgain(event, occurrence, at)`; it is kept in state `remind.again` as `[{event, occurrence, at}]`, survives a restart, and is dropped when the event is over, moved or deleted. When the event starts before those 10 minutes pass, the word is "When it starts".

## 7. Data

### Task (`core/tasks.rs`), all `#[serde(default, skip_serializing_if = ...)]`
| Field | Type | Meaning |
|---|---|---|
| `at` | `Option<Time>` (as "14:00") | hour on the planned day `start`; ignored without `start` |
| `minutes` | `Option<u32>` 1..=1440 | planned length |
| `spent` | `u32` minutes | worked with the timer |
| `evening` | `bool` | this evening; counts only while `start` is that day |
| `someday` | `bool` | kept for later; with it `start` and `at` are none |
| `state` | `Option<String>` | "doing", "waiting"; unknown text reads as to do and is kept. Done is only `done` |

`start` is now the **planned day**, `due` the last day. No stored value changes.
- `day()` (replaces `anchor`) = `start` or else `due`.
- Late: open, `due < today`, `start != today`. Carried over: open, `start < today`, not late. On Today: `start <= today` or `due <= today`, open, not someday; the groups: Late; evening (`evening && start == today`, or `at >= 18:00`); the rest. A carried row shows the day it was planned for, faint.
- "Move to today": `start = today`, `at = none`; `due` stays and its red word too.
- Someday clears `start`, `at`, `evening`; giving a day clears `someday`. Clearing `start` clears `at` and `evening`. One function `plan(&mut self, day, at)` does this for all callers and the bridge.
- **Values that cannot be read.** One serde module `core/clock.rs` writes hours as "14:00" and reads "14:00" and "14:00:00". A value in `at`, `minutes`, `spent`, `evening`, `someday`, `state` or in a project's `icon`, `status`, `target` that cannot be read counts as not set, never hides the thing, and is written back as it was until the person sets that field: `enum Kept<T> { Set(T), Raw(serde_json::Value) }` behind a getter and a setter. Tests: `"at": "25:00"`, `"minutes": "long"`, `"minutes": 0`, `"spent": -3`, each opened, saved after another field changed, and compared.
- Calendar place of an open task with `start < today`: it stays drawn in the past only when it has an hour; the sidebar lists it under Carried over.

**Quick text** (`parse_quick`): new `at`, `minutes`, `evening`, `someday`, and which day it is. "fri", "tomorrow", "12 may" set `start` (before: `due`); "by fri", "due fri", "until fri" set `due`. Hours: "14:00", "9.30", "2pm", "at 14" (a bare number only after "at"); an hour without a day means today, or tomorrow when it has passed. Lengths: "30m", "30 min", "1h", "1h30", "1.5h"; "14:00-15:30" gives hour and length. "tonight", "this evening": today and evening. "someday". Words count only as whole words and outside quotes; the chips show what was read, and a click on a chip's close puts the words back in the title. The old tests that expect `due` for a plain day change to `start`.

### Page (`core/pages.rs`), front matter
`icon: tag teal`: the name of a drawn icon and, after a space, a tint; unknown name = no icon, kept. `journal: 2026-11-18`. Add to `Page`, reader, `to_text`, `rescan`. A journal page is a note in the folder `Journal`, file `2026-11-18.md`, title "2026-11-18" (shown as a date). When two files have the same day the older one is used and both stay in the list.

### Project (`core/projects.rs`)
`icon: Option<String>` (as pages, color from the project), `status: Option<String>` ("later"; none = active; `archived` stays as it is), `target: Option<Date>`.

### Config
`show_tabs: true`, `row_height: "normal"`, `text_wide: false`, `day_ends: 18` (clamped to `day_starts + 1..=24`), `second_zone: Option<String>`, `rest_after: Option<u32> = Some(25)`, `history_days: 90`. Remove nothing; `calendar_tray` now means "sidebar open in the calendar" and is read once, then unused.

### Window state (`ws.state`)
`favorites`, `tabs`, `sidebar.folded`, `tasks.look.*`, `shelf.look.*`, `shelf.views.*`, `today.display`, `timer`, `agents.seen`, `remind.again`. Each reader falls back to the default when the JSON is of another shape.

### Everywhere
Each new field goes also into `bridge/items.rs` (`item`, `Wish`, `new_task`; names as here, `state` limited to "todo", "doing", "waiting"), the texts in `bridge/tools.rs`, `core/search.rs` (`is:doing`, `is:someday`, page icon ignored), imports and exports (Markdown task lists write "(14:00, 45 min)" only in the text export), `ui/samples.rs` (example uses blocks, lengths, states, one journal day, icons), `docs/integration.md`.

## 8. New features: exact behavior

1. **Time blocks and lengths.** Sections 6 and 7. The planned total sums `minutes` of open tasks of that day; tasks without a length count 0 and are named: "3 h 25 min planned, 2 without a length" in the tooltip.
2. **Free time** = from the later of now and `day_starts` to `day_ends`, minus the union of events with hours and time blocks. All-day events take nothing. After the day: no word.
3. **Focus timer.** State `timer {task, started, banked_seconds, running}`. Start on another task banks the first one's time in its `spent` and switches. Pause banks. Stop and tick bank and end. Whole minutes go into `spent`, rounded to the nearest, as one undo step "Worked 25 min on ...". When the app was closed while it ran, at the next start it asks once in a message that waits: "The timer ran on for 3 h." with "Keep 24 min" and "All" (24 min = until the last saved beat, written every 60 s in state). Both send `Cmd::KeepTime(minutes)`; closing the message keeps the 24 min. After `rest_after` minutes one message: "25 minutes. Time for a short rest?" with "Pause". When `minutes` is reached the bar is full and turns Yellow; no sound. The window redraws once a second only while the pill is visible.
4. **This evening, Someday, State.** Sections 6 and 7.
5. **Board, Week, Matrix.** Section 6. They write only existing or new fields, so they agree with each other.
6. **Favorites, tabs.** Section 5.
7. **Journal.** Section 6. Ctrl+J opens today. The agent tools see it as a note.
8. **Icons** for pages and projects. In lists, tabs, links and breadcrumb the icon replaces the kind's icon.
9. **Saved views** of notes and documents. Section 6.
10. **Page history.** Store `core/history.rs`: `.aevora/history/<page id>.jsonl`, one closed version a line: `{at, by, words, title, text}`; `by` = "you", "outside", or `{agent: name}`.
   - **Who.** `enum Author { You, Agent(String), Outside }`. `Pages::set_body(id, body, author)`: the editor and take-back pass You, `bridge/items.rs` the agent. `absorb` (the rescan) reports Outside itself. Links rewritten by a rename keep the page's open version and never start one.
   - **Open version.** It lives in memory, one per page, and changes with each edit without touching the disk. It is closed and appended once: when the author changes, 10 minutes after its first change at the next change or tick, when the page is left, when the workspace closes. For a crash each save also writes `<page id>.open.json` (small, replaced); at the next start it is added to the lines and removed.
   - **First change** of a page without history first adds the text as it was, `by` "you", with the page's own time.
   - **Outside.** The file is already new when it is seen. The text before is added only when it is still in memory (`page.body`) or equals the last line; otherwise the history goes on with the new text and shows "Changed outside. The text before is not known."
   - **Disk.** Two new jobs of the saving thread: `Job::AppendLine { path, bytes }`, and `Job::TrimHistory { path, days, count, bytes }`, which rewrites the file atomically and is sent only when a limit is passed. Limits: `history_days`, 200 versions, 4 MB a page; the oldest go first, the newest never. A line that cannot be read is skipped. A failure never blocks saving; one message tells it.
   - Tests: ten saves in a minute make one line; an agent between two edits makes three; a crash keeps the open version; an outside change with and without the text in memory; a rename that rewrites 50 links makes no lines; `Writer` sends no rewrite below the limits.
   - `keep_earlier_text` in `bridge/items.rs` writes here too; the folder `agents/earlier/` is still written as today, so nothing documented is lost.
   - Putting a page in the trash keeps the file; removing it for good deletes it. Backups leave the hidden folder out today, so history is not in them; Settings says so in one line.
   - Differences: by words with a longest common subsequence inside changed lines (Myers over lines first, own code, about 120 lines; above 5,000 changed words by lines only). Added: tint paper of the author (Green you, Purple agents, Neutral outside) behind the text; removed: struck and faint.
   - "Restore this one" sets the text as a normal edit: undo works, and it becomes a new version.
   - `docs/storage-and-privacy.md` names the folder.
11. **Project activity.** Read, not stored: done tasks (`done`), pages and canvases changed or made (`updated`, `created`), agent entries (`Activity`) whose canvas or thing is in the project. Same thing on the same day once.
12. **Second time zone.** From the zone list that events use. State in config. The head shows the abbreviation, or the city when there is none.
13. **Open link.** First `https://` address in place, then description. Opened with the call that page links use. Tooltip shows the host.
14. **Agent runs.** Section 6. Grouping is for showing only; `activity.jsonl` stays as it is. `Records` keeps a list for this session, `done: Vec<(Timestamp, String, Step)>` (time of the activity entry, agent, step), filled in `agent/news.rs` where the steps are made (`on_canvas`, `in_lists`) and emptied of what was taken back in `news::forget`. A run finds its steps there by agent and time. Steps on a canvas from earlier sessions are found as today with `is_open`. Notes, tasks and events of earlier sessions have no Undo.
15. **Row height, width of the text.** Settings; apply at once.

**Left out on purpose:** sections in projects (states already make the columns), covers, link graph (the Linked panel shows the same), two pages side by side, small floating windows, tentative events, own databases, prompts to a model, colored emoji, fetched link pictures.

## 9. Keyboard and names

- Order of Tab: strip, rail, sidebar, bar, content, side panel. F6 and Shift+F6 jump between these six. On a canvas F6 first walks the canvas's own bars as now; `next_bar` returns whether it moved, and only when it did not does `app.rs` go on to the next part (Shift+F6 the other way round, coming in at the last bar).
- Lists are one stop each; arrows move inside (tasks, tables, sidebar, board, months, segments, tabs). Escape closes the topmost: menu, dialog, panel, picked rows.
- Names that stay (tests look for them): Show the sidebar, Hide the sidebar, Search or run a command, New, Quick capture, Inspector, Close the inspector, Undo, Filter, More, Calendar options, Empty the trash, Pin to the sidebar, Dismiss, Start empty, Look at an example, Change, Remove it; groups Date, Start, Priority, Project, Starts, Ends, Repeat.
- New names: New tab, Close <title>, Show the day, Move to today, Pick a day, Start the timer, Pause the timer, Stop the timer, Add to favorites, Remove from favorites, Display, Group, Restore this one, Open link, Add an icon.
- "Quick capture" moves from the sidebar into the New menu: tests that click it open "New" first. This is the one move that costs edits.
- The cases for `reach.rs` and `look.rs` (section 11) cover also: Home with the day, Board, Week, Matrix, Someday, Journal, History, project tabs, Agents, the table's column menu, tabs, timer.
- Drop places and blocks have names: "Check the proofs, 11:30 to 12:15, planned task".
- Color never stands alone: late has a word, flags have a name, states have words.

## 10. Delete

- Fonts: five Newsreader files, their licence entry in the notices, `Weight` cuts.
- `ui/light.rs`, in two steps. F1 moves `fade_ends`, `fade_sides`, `follow_the_minute` to `kit/mod.rs` and leaves the file with thin deprecated versions of the rest, so that every caller compiles: `rise` and `risen` draw the ring, `sky`, `paint_sky`, `glow`, `paint_bands` a flat sheet fill, `sun`, `arcs`, `rays` nothing. The lead deletes the file in step L.
- `views/home/day.rs`: hours line, sky, next card, sentence of the hour. `views/projects/page.rs`: band. Project suns in `parts.rs` (ring instead). `kit/layout.rs`: old `empty`, sheet for the inspector. Palette preview (`parts/preview.rs` if nothing else uses it). `calendar/tray.rs` is replaced by the sidebar (deleted in step L). The 14-day strip in `tasks/day.rs` becomes the journal's week strip.
- `docs/design-system.md` is written anew from sections 1-5; `features.md`, `storage-and-privacy.md`, `limitations.md`, `integration.md` follow.

## 11. Order of work

**Foundation**, strictly one after the other: F2, then F1, then F3. The app compiles and all tests pass after each; old views look plain but work.

- **F2 data** owns: all of `crates/core` except `core/src/canvas/svg.rs`; all of `crates/bridge`; `ui/samples.rs`. Makes: fields, `clock.rs`, `Kept`, `plan`, `day()`, `parse_quick`, `history.rs`, the two jobs, `Author`, config, search, tools. It also makes the smallest edits in `crates/desktop` that keep the app compiling, and nothing more: `anchor` to `day()`, the new fields of `QuickTask`, the author at the callers of `set_body` (`pages/page.rs`, `agent.rs`). Tests: an old workspace opens and is written back byte for byte the same when nothing changes; unknown and unreadable values survive; history (8.10); a table of 40 phrases for the parser.
- **F1 look** owns: `core/src/canvas/svg.rs` (tints), and in `ui/`: `theme.rs`, `fonts.rs`, `icons.rs`, `icon_table.rs`, `brand.rs`, `light.rs`, `toast.rs`, `kit/*`, `parts.rs`, `parts/*`, `assets/*`. Makes: colors, type, `digits`, `short_day`, `drag`, menu, date, length, icon and color menus, `table`, `ring`, property chip, list bar, `TaskRow`, `Block`, `BoardCard`, small month, messages with two words and `ask`. The contrast test comes first. Old names stay as deprecated aliases: no file of a view is edited. Test names in `ui/tests.rs` that this step changes are fixed by F1.
- **F3 frame** owns: `app.rs`, `rail.rs` (new), `sidebar.rs`, `tabs.rs` (new), `timer.rs` (new), `shell.rs`, `route.rs`, `commands.rs`, `chrome.rs`, `palette.rs`, `capture.rs`, `sheets.rs`, `reach.rs`, `tests.rs`, `look.rs`, `testing.rs`, `measure.rs`, `lib.rs`, `main.rs`, `views/mod.rs`, `crates/desktop/Cargo.toml`. Makes: the routes, tabs, timer, `Cmd` (`OpenTab`, `CloseTab`, `NextTab`, `PrevTab`, `ReopenTab`, `KeepTime`, `RemindAgain`), a plain placeholder file for every new view, and the stubs of the contracts below. It edits a view only where the new `Route` does not compile otherwise.

**Cases.** Every folder of a view has `cases.rs` with `pub fn cases() -> Vec<Case>` (`Case { name, route, act, reach, look }`), empty stubs from F3. `reach.rs` and `look.rs` collect them and are not edited again. A package adds its rows there: Home with the day, Board, Week, Matrix, Someday, several picked (A); table with its column menu, gallery, slash menu, History, Journal (B); four spans, quick entry, second zone (C); canvas with a chosen object (D); project tabs, search, trash (E); runs, settings, welcome (F). Tabs, rail and timer are F3's own.

**Packages**, in parallel after F3; each owns its files alone.

| Package | Files under `ui/` | Makes |
|---|---|---|
| A Tasks and Today | `views/tasks.rs`, `views/tasks/*` (new `board.rs`, `week.rs`, `matrix.rs`, `cases.rs`), `views/home.rs`, `views/home/*`, `views/details.rs`, `views/details/*` | Today and other days, four layouts, details, several picked |
| B Pages | `views/pages/*` (new `history.rs`, `journal.rs`, `table.rs`, `gallery.rs`, `cases.rs`) | tables, gallery, saved views, editor look, slash and link menus, history, journal |
| C Calendar | `views/calendar/*` (new `day_panel.rs`, `cases.rs`), `views/event_details/*`, `remind.rs` | day to agenda, blocks, second zone, quick entry, reminders |
| D Canvas | `views/canvas/*` (new `cases.rs`) | list, scene, bars, F6 |
| E Projects, search, trash | `views/projects.rs`, `views/projects/*` (new `activity.rs`, `cases.rs`), `views/search.rs`, `views/trash.rs` | list, project tabs, progress, activity, search, trash |
| F Agents, settings, welcome | `views/agents.rs`, `agent.rs`, `agent/*`, `views/settings.rs`, `views/settings/*` (new `cases.rs`), `welcome.rs`, `start.rs`, `files.rs` | runs with Undo, settings, welcome |

Contracts, made as stubs in F3 so that nobody waits: `calendar::DayPanel::show(ui, shell, day)` (C, used by A); `calendar::MonthOf::show(ui, shell, project)` (C, used by E); `tasks::Tasks::scoped(scope)` (A, used by E); `pages::Table::scoped(shelf, project)` (B, used by E); `kit::drag` (F1, used by all). A package that needs a change in a foundation file asks the lead; it does not edit it.

**L, last step, the lead**: delete `light.rs`, all deprecated aliases, unused `Txt` names, the five Newsreader files with their notice, `calendar/tray.rs`, `parts/preview.rs` if unused, icons nobody uses; write the docs (section 10).

**Then** the lead looks at every picture of `look.rs` in both themes at 1440 x 900, 760 x 800, 480 x 800 and at zoom 1.5 beside `mock/`; runs all tests; measures start time, frame time with 5,000 tasks on the board and the size (limit 28 MB; the owner's limit is 35 to 40).

**Done means**: all tests and lints pass; no view uses a color, size or radius that is not named here; at most one filled accent button in a view; every feature of section 8 has a test that uses it through its control; the program is under 28 MB.

## Appendix: contrast

Computed with `tools/tokens.js` (WCAG 2). "ink" is `text`.

```
## light
text #18181B sheet 17.7 frame 16.0 sunk 16.4 raised 17.7 board 16.6 hover 14.9 picked 15.4 selected 14.0 chosen 15.4 lane 16.4 lcard 17.7 
soft #3D3D44 sheet 10.8 frame 9.7 sunk 10.0 raised 10.8 board 10.1 hover 9.1 picked 9.4 selected 8.5 chosen 9.4 lane 10.0 lcard 10.8 
muted #55555E sheet 7.4 frame 6.7 sunk 6.8 raised 7.4 board 6.9 hover 6.2 picked 6.4 selected 5.8 chosen 6.4 lane 6.8 lcard 7.4 
faint #62626C sheet 6.0 frame 5.4 sunk 5.6 raised 6.0 board 5.6 hover 5.1 picked 5.3 selected 4.8 chosen 5.3 lane 5.6 lcard 6.0 
accentText #A8390A sheet 6.5 frame 5.8 sunk 6.0 raised 6.5 board 6.0 hover 5.4 picked 5.6 selected 5.1 chosen 5.6 lane 6.0 lcard 6.5 
good #1F6F43 sheet 6.2 frame 5.6 sunk 5.7 raised 6.2 board 5.8 hover 5.2 picked 5.4 selected 4.9 chosen 5.4 lane 5.7 lcard 6.2 
warn #7F4A00 sheet 7.3 frame 6.6 sunk 6.8 raised 7.3 board 6.8 hover 6.1 picked 6.3 selected 5.7 chosen 6.3 lane 6.8 lcard 7.3 
danger #B3261E sheet 6.5 frame 5.9 sunk 6.1 raised 6.5 board 6.1 hover 5.5 picked 5.7 selected 5.2 chosen 5.7 lane 6.1 lcard 6.5 
agent #5B45B0 sheet 7.2 frame 6.5 sunk 6.7 raised 7.2 board 6.7 hover 6.0 picked 6.3 selected 5.7 chosen 6.3 lane 6.7 lcard 7.2 
accent on sheet 5.1 frame 4.6 onAccent 5.1 | off on sheet 4.02 frame 3.63 hover 3.38 picked 3.50 selected 3.17 chosen 3.50 lcard 4.02 | white on goodFill 4.6 sel/frame 1.14 text/selText 13.3 tip 15.1
neutral solid/sheet 4.8 solid/paper 4.0 text/paper 11.5 ink/paper 14.6 muted/paper 6.1 text/wash 12.7
red solid/sheet 4.5 solid/paper 3.6 text/paper 8.4 ink/paper 14.3 muted/paper 5.9 text/wash 9.5
orange solid/sheet 3.8 solid/paper 3.1 text/paper 7.7 ink/paper 14.5 muted/paper 6.0 text/wash 8.6
yellow solid/sheet 3.8 solid/paper 3.3 text/paper 8.3 ink/paper 15.1 muted/paper 6.3 text/wash 9.2
green solid/sheet 4.0 solid/paper 3.4 text/paper 7.9 ink/paper 14.8 muted/paper 6.2 text/wash 8.8
teal solid/sheet 4.5 solid/paper 3.7 text/paper 8.2 ink/paper 14.6 muted/paper 6.1 text/wash 9.1
blue solid/sheet 4.5 solid/paper 3.6 text/paper 8.3 ink/paper 14.5 muted/paper 6.0 text/wash 9.2
purple solid/sheet 4.9 solid/paper 3.9 text/paper 8.7 ink/paper 14.1 muted/paper 5.9 text/wash 9.9
pink solid/sheet 4.4 solid/paper 3.6 text/paper 8.1 ink/paper 14.3 muted/paper 5.9 text/wash 9.1
## dark
text #EDEDF0 sheet 15.7 frame 16.7 sunk 14.7 raised 14.4 board 16.3 hover 14.2 picked 13.4 selected 12.9 chosen 12.2 lane 15.2 lcard 13.4 
soft #C8C8CE sheet 11.0 frame 11.7 sunk 10.3 raised 10.1 board 11.4 hover 10.0 picked 9.4 selected 9.1 chosen 8.6 lane 10.6 lcard 9.4 
muted #A6A6AF sheet 7.6 frame 8.1 sunk 7.1 raised 7.0 board 7.9 hover 6.9 picked 6.5 selected 6.2 chosen 5.9 lane 7.3 lcard 6.5 
faint #96969F sheet 6.3 frame 6.7 sunk 5.9 raised 5.7 board 6.5 hover 5.7 picked 5.3 selected 5.1 chosen 4.9 lane 6.0 lcard 5.3 
accentText #FFA273 sheet 9.3 frame 9.9 sunk 8.7 raised 8.5 board 9.7 hover 8.4 picked 8.0 selected 7.7 chosen 7.3 lane 9.0 lcard 8.0 
good #7FD3A0 sheet 10.3 frame 10.9 sunk 9.6 raised 9.4 board 10.6 hover 9.3 picked 8.7 selected 8.4 chosen 8.0 lane 9.9 lcard 8.7 
warn #EBC06B sheet 10.8 frame 11.4 sunk 10.1 raised 9.8 board 11.1 hover 9.7 picked 9.2 selected 8.8 chosen 8.4 lane 10.4 lcard 9.2 
danger #FF9187 sheet 8.5 frame 9.0 sunk 7.9 raised 7.7 board 8.7 hover 7.6 picked 7.2 selected 6.9 chosen 6.6 lane 8.1 lcard 7.2 
agent #B5A4F2 sheet 8.4 frame 8.9 sunk 7.8 raised 7.7 board 8.6 hover 7.6 picked 7.1 selected 6.9 chosen 6.5 lane 8.1 lcard 7.1 
accent on sheet 7.9 frame 8.4 onAccent 7.9 | off on sheet 4.21 frame 4.47 hover 3.80 picked 3.58 selected 3.45 chosen 3.27 lcard 3.58 | white on goodFill 6.7 sel/frame 1.30 text/selText 9.8 tip 15.6
neutral solid/sheet 7.2 solid/paper 5.1 text/paper 10.5 ink/paper 11.2 muted/paper 5.4 text/wash 13.2
red solid/sheet 6.6 solid/paper 4.8 text/paper 10.2 ink/paper 11.3 muted/paper 5.5 text/wash 12.7
orange solid/sheet 8.0 solid/paper 5.4 text/paper 10.0 ink/paper 10.6 muted/paper 5.1 text/wash 12.9
yellow solid/sheet 9.8 solid/paper 6.3 text/paper 9.8 ink/paper 10.1 muted/paper 4.9 text/wash 13.0
green solid/sheet 8.8 solid/paper 5.5 text/paper 9.7 ink/paper 9.9 muted/paper 4.8 text/wash 13.2
teal solid/sheet 8.6 solid/paper 5.4 text/paper 9.6 ink/paper 10.0 muted/paper 4.8 text/wash 13.0
blue solid/sheet 7.7 solid/paper 4.8 text/paper 9.2 ink/paper 9.8 muted/paper 4.8 text/wash 12.6
purple solid/sheet 7.2 solid/paper 4.7 text/paper 9.4 ink/paper 10.3 muted/paper 5.0 text/wash 12.5
pink solid/sheet 7.6 solid/paper 5.3 text/paper 10.2 ink/paper 11.0 muted/paper 5.3 text/wash 13.0
```
