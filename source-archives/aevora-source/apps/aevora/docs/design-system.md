# Design system

Aevora is one calm surface: a grey window, one white sheet, one typeface and hairlines. Everything here is code in `crates/desktop/src/theme.rs`, `fonts.rs`, `icons.rs`, `brand.rs`, `kit/` and `parts.rs`. Views use those and choose no color or font size of their own.

## Rules

- Text leads. Titles are dark, and what stands beside them is small and faint. What is not set is not shown in a list.
- One accent, and rarely: the main button of a view, today, the line of now, the ring of the keyboard, the place where something can be dropped, chosen objects on a canvas, what is switched on, and links in a text. A chosen row is grey.
- Purple is an agent, green is done, red is late. Color never stands alone: a flag has a name and late has a date.
- Nothing jumps. The columns at the right of a row have fixed widths, and tools under the pointer take their place.
- Everything can be reached with the keyboard, has a name for screen readers and shows a ring.
- Everything shown works. There is no sharing, no sync and no picture of a person.
- Words are short and plain, in sentence case.

The mark is a half sun on a bar. The same half sun stands at the line of now in the calendar.

## Color

The tables are in `theme.rs`, one for light and one for dark.

| Token | Used for |
| --- | --- |
| `sidebar` | The window: rail, sidebar and tabs |
| `canvas` | The sheet |
| `field`, `code`, `card` | Fields, code, quiet panels |
| `menu` | Menus, dialogs, buttons with an edge |
| `hover`, `press` | Under the pointer, held down |
| `selected` | The place a person is in, and a button that is on |
| `picked`, `chosen` | The chosen row on the sheet, and in something raised |
| `track`, `seg_on` | The ground of segments, and the one that is on |
| `line`, `line_strong` | Dividers and the edge of the sheet; the edge of buttons, chips and raised things |
| `text`, `soft`, `muted`, `faint` | Four steps of text |
| `box_line`, `toggle_off` | The edge of checkboxes and fields, a switch that is off. Never text. |
| `accent`, `accent_wash`, `accent_text`, `strong` | The accent, the drop place, words in the accent, the main button |
| `good`, `good_fill`, `warn`, `danger`, `agent` | Meaning, never decoration |
| `night` | Weekends and hours outside the day |
| `lane`, `lane_card`, `lane_edge` | A column of a board and its cards |
| `board`, `dots` | The ground of a canvas and its grid |
| `tip`, `tip_text` | Tooltips |

Nine tints color projects, events, tags and canvas objects. Each has a `solid` for dots, bars and lines, a `paper` and a quieter `wash` as fills, and a `text` for words on both. A tag gets its tint from its name (`kit::tag_tint`), the same everywhere. An exported SVG has the same colors: `core/src/canvas/svg.rs` has its own copy, and a test compares the two.

Tests check the contrast of every text token on every surface it lies on. `faint` keeps at least 4.4 to 1.

## Type

Geist in three cuts, Regular, Medium and SemiBold, and Geist Mono for code. There is no italic cut: emphasis in a page is slanted by the program.

| `Txt::` | Size and line | Cut and color | For |
| --- | --- | --- | --- |
| `title` | 32 / 40 | SemiBold | The title of a page or a project |
| `view`, `view_side` | 26 / 34, 17 / 34 | SemiBold, faint | The title of a view, and the count or date beside it |
| `number` | 22 / 30 | SemiBold | "13 of 21" |
| `item` | 18 / 25 | SemiBold | The title of a task or an event |
| `dialog`, `empty` | 17 / 24, 16 / 24 | SemiBold | Dialogs, empty places |
| `read`, `read_small` | 15.5 / 25, 14 / 21 | Regular | Pages, descriptions |
| `Txt::new` | 13.5 / 20 | Regular | Rows and fields |
| `section` | 13.5 / 20 | SemiBold | The head of a group |
| `control` | 13 / 20 | Medium | Buttons, segments, tabs |
| `detail`, `label` | 12 / 16 | faint | Side facts, names over fields |
| `tick` | 11.5 / 14 | Medium, faint | Keycaps and hours |

`narrow(true)` makes the two large titles smaller in a narrow window. `kit::digits` draws hours, lengths and counts with digits of one width, so that columns of numbers stand still.

## Window

| Part | Size |
| --- | --- |
| Rail | 52 wide, the whole height |
| Sidebar | 200 to 360 wide |
| Strip with the tabs | 40 high |
| Sheet | 8 from the right and lower edge, corner 10 |
| Bar of a view, bar of a list | 44 high, 56 high |
| Details beside the page | 400 wide at first, at most 40 % of the sheet, inside it |

Under 1000 points only one of sidebar and details is open beside the page. Under 760 the sidebar lies over the page and the strip shows one tab. Under 560 the rail goes too: the mark at the left of the strip opens it together with the sidebar.

## Shapes and height

Corners are 4 for keycaps, 5 for chips and events, 6 for menu rows, 7 for buttons and fields, 8 for cards, 10 for sheets and menus, 12 for the bars of a canvas and 14 for the palette and dialogs.

| Level | For |
| --- | --- |
| One | What lies a little higher, such as the chosen segment |
| Two | Menus, messages, bars over a canvas, what is dragged |
| Three | The palette, dialogs, a panel over the page |

`theme::raise` draws the shadows, the fill and the edge. There is no blur, because the renderer has none.

Icons are 16 in rows, 18 in the rail and 14 in tabs and chips. A button is 28 high, a small one 24 and a large one 36. Things to click are at least 28 square, or 24 in a row.

Motion takes at most 160 ms and only says where something came from. "Move less" in Settings turns it off. A window at rest draws at most once a minute, or once a second while the timer is shown.

## Parts

- `Btn` and `IconBtn`: one main button in a view (`primary`). An icon button always has a name, which is also its tooltip.
- `TaskRow`: the one row for a task: box, title, small marks, flag, project, day and length. In a narrow window it has two lines. `parts::row` also has the card of a board.
- `Block`: an event or a task between hours, in the calendar and on Today.
- `kit::menu`, `context`, `popover`: all menus. Arrows, letters and `Esc` work in each. What deletes stands last and in red.
- `views/details/act.rs` has the one menu for a task. Every list uses it.
- `kit::property`: a chip for one value. A dashed one is not set yet.
- `kit::drag`: one payload for the whole app, so a task can be dropped on a day, a board, a project or an hour. Each drag can also be done from a menu.
- `kit::empty`: an icon, one title, one sentence and one button.
- `Toasts`: messages at the bottom, at most three, for 6 seconds. One that asks something waits for an answer.

## Focus and keyboard

- The ring is 2 points in the accent, around a button and inside a row. It shows when the keyboard was used last.
- `Tab` goes through strip, rail, sidebar, bar, content and details. `F6` jumps between them.
- A list is one stop. Arrows move inside it.
- When a menu, a dialog or the details close, the keyboard goes back to where it came from.
- All commands are in one table, `commands.rs`. The palette, the list of shortcuts, menus and tooltips read it.

## Icons

One set with one stroke width, 1.6 on a grid of 24. To add one, put its Hugeicons name in `scripts/icons.json`, or `vouy:name` for a file of Vouy's `app/assets/icons`, and run `node scripts/icons.mjs <folder>` with an unpacked copy of the npm package `@iconify-json/hugeicons`.

The icons that a page or a project can have are in `kit/pickers.rs`. Their names are written into files, so none may be taken out.
