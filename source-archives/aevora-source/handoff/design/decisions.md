# Decisions after the two reviews

"Taken" means as proposed. "Taken, changed" means the flaw is right and the cure is another one; the reason stands beside it.

## Review of the look

| Flaw | Decision |
|---|---|
| Board too close to one brand, weak in dark | Taken. Tokens `lane`, `lane_card`, `lane_edge`; dot and name, no chip; "New" muted |
| Loud outlines of planned tasks | Taken. Quiet fill, line_strong edge, the same bar as events. New events are Blue (or the project's tint) |
| Orange too often | Taken, and further: the caret, the timer, the outline mark of a page and the plus in the palette lost it too. Past loads are `off`, not `muted`: beside `text` the two would look alike |
| Three suns in one corner | Taken. Home is a plain house, `home-sun.svg` is deleted |
| Now line looks broken | Taken, changed. Drawn over blocks at 45 %, hour labels hidden within 18 px. But the line stops behind the words of a block: with the text drawn after the line, as proposed, the title of the running event still looked struck out, and struck means done here |
| Canvas flat | Taken. Neutral frames, yellow notes, height from the text, text with a ground, connectors that end at objects |
| Digits do not line up | Taken. `kit::digits`. Checked: egui 0.38 cannot switch on the font's own even digits |
| Empty bar over lists | Taken. Bar of a list, 56 high, with title and count. Content starts about 108 px from the top of the sheet instead of 140 |
| Order of columns changes with the width | Taken, changed. One order everywhere: flag, project, day or time, length. The late day stands in the day column and not first, because the other review asks for exactly one place for it, and one place is simpler. Project column left aligned, 102 |
| Facts of a project shown three times | Taken |
| Week too crowded | Taken |
| Ring of rings in menus | Taken. The chosen day in the date menu now has a `text` outline for the same reason |
| Mark for steps | Taken. Ring and 2/5 |
| Matrix | Taken |
| Missing pictures | Taken, all of them: gallery, journal, event-entry, calendar-agenda, search, projects, page-history, each in both themes |
| Contradictions (switch, Dark chosen, done tasks) | Taken. Written once in section 4 |

## Review of the build

| Flaw | Decision |
|---|---|
| F1 and F2 at the same time | Taken. F2, F1, F3 |
| light.rs and old names | Taken. Aliases in F1, step L at the end |
| Shared files, reach.rs, look.rs, docs | Taken. `cases.rs` in each folder. A script checked the lists: every file under `ui/` has exactly one owner |
| Routes | Taken. Section 5, Routes. `Route::Journal` stays a route of its own |
| Shared drag | Taken, changed. The payload lives in egui's own `DragAndDrop` through `kit::drag`, not in `Shell`: F1 comes before F3, and kit does not know `Shell` |
| History: author, text before | Taken |
| History: storage | Taken |
| Undo of agents | Taken. The mockup has the new sentence, and an old run without Undo |
| Keys for priority, T, D | Taken |
| F6 | Taken |
| Unreadable values | Taken. `Kept<T>` |
| Tabs and "Start where I left off" | Taken |
| Width of the week | Taken, changed. The limit is 1040, not 1060, because "No day" is 176 wide now instead of 196 |
| Day column 36 too narrow | Taken, changed. 48, 64, 92 as proposed, but no "Tmrw": tomorrow shows its weekday like the other near days. An abbreviation that nobody says is against the rule of plain words |
| `off` below 3:1 | Taken. 7E7E88 and 787882; lowest value 3.17 light, 3.27 dark |
| Messages with two words, snoozing | Taken. `Toast.actions` holds a list already; only `offer` was limited to one |
| Home on another day | Taken |

## Refused

Nothing was refused as a whole. Refused in part, with the reasons above: the text after the line for a running event; the late day before the flag; the payload in `Shell`; "Tmrw"; 1060; `muted` for past loads.

## Found on the way

- The planned time of the example day was wrong (4 h 25 min for tasks of 3 h 25 min), and so were the totals of the week and the "3 of 5 done" of the page. The pictures now add up.
- In the week, Friday was drawn as over full although its planned time did not exceed the free time. It now has 8 h 30 of tasks, which does.
- The palette showed calendar text through its scrim. Fixed.
