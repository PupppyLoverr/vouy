# V-O-U-Y VIDEO 2: design rules

This file says how the window of V-O-U-Y VIDEO 2 looks and behaves. It describes the final design and nothing
else. Whoever builds a part of the window in `crates/vv-desk-*` builds it from this text.

- The text wins. Where a picture in `docs/design/` shows something else, section 13 names the difference and the
  text is right.
- Values come from one file, `docs/design/tokens.css`. Section 2 repeats them. If the two ever differ, the file is
  right and this text has a fault that must be repaired.
- Contrast numbers are calculated by `docs/design/contrast.py`, which reads `tokens.css`. Run it after any change
  of a colour. It stops with an error when a rule of section 2.3 is broken.
- The owner asked for a window that is "modern and minimalist and very nice and very convenient to use". Every
  rule here serves that sentence and the speed of a person who edits all day.

Stage 1 builds the window for work by hand. The logic of control by an AI is stage 2. In stage 1 the parts that
show an AI (section 7) are built as views over one small data type with made-up data, so that they can be seen,
tested and judged before the logic exists.

## The pictures

All pictures are in `docs/design/`. They are 1680 x 1050 unless the name says 1280x800. They were drawn in a
browser from the same tokens, before the last decisions were taken, so some differ from the text (section 13).
Pictures 01 to 16 use a made-up film, "Borrowed light" (24:06, 7 chapters, 40 scenes, 30 tracks). Pictures 17 to
30 use the real sample film "Eight minutes" (5:02, 8 chapters, 26 tracks).

| Picture | Shows |
|---|---|
| `01-editing-trim.jpg` | The frame at work: a trim with two frames, footage in the left side, settings in the right side |
| `02-editing-trim-1280x800.jpg` | The same in a small window |
| `03-editing-trim-light.jpg` | The same in the light colours |
| `04-sides-closed.jpg` | Both sides closed |
| `05-thirty-tracks.jpg` | Thirty tracks in seven groups, Pictures open |
| `06-tall-film.jpg` | A film that is taller than wide |
| `07-first-minute.jpg` | An empty film |
| `08-start-page.jpg` | The start page |
| `09-left-side-lists.jpg` | The seven lists of the left side (drawn as a menu, now tabs) |
| `10-whole-film.jpg` | The whole film by chapters and scenes |
| `11-hand-over.jpg` | The sheet that hands a part to an AI |
| `12-ai-edits-scene.jpg` | An AI edits one scene while the person edits another |
| `13-ai-edits-scene-1280x800.jpg` | The same in a small window |
| `14-ai-edits-scene-light.jpg` | The same in the light colours |
| `15-ai-paused-note.jpg` | The AI paused, a note being written |
| `16-since.jpg` | What changed while the person was away |
| `17-colour.jpg` | Colour |
| `18-sound.jpg`, `19-sound-1280x800.jpg` | Sound |
| `20-movement.jpg`, `21-movement-1280x800.jpg` | Movement |
| `22-words.jpg` | Words |
| `23-masks-and-tracking.jpg` | Masks and tracking |
| `24-all-settings.jpg` | All settings and Effects (drawn as one view, now two) |
| `25-all-settings-graph.jpg` | Effects as a graph |
| `26-cameras.jpg` | Cameras |
| `27-export.jpg`, `28-export-1280x800.jpg` | Export and its queue |
| `29-settings.jpg` | Settings |
| `30-library.jpg` | The library |

## 1. Principles

1. **The film first.** The picture is the largest thing in the window. Nothing is drawn over it except what the
   person asks to see there (a path, a mask, a safe area) and the small picture of an AI's work, which the person
   can close. No AI colour is ever filled inside the picture.
2. **One frame.** There are no workspaces. The top bar, the picture with time and play under it, the strip with the
   whole film, and the bottom line stay where they are in every state. A tool takes the place of the timeline and
   gives it back.
3. **Panes without boxes.** Regions are told apart by their surface and their place, not by borders, cards or
   title bars. A line is drawn only where two surfaces cannot do the work.
4. **Few things, typeable.** The right side shows the few settings used most. Every number can be typed. All the
   rest is one step away, under the same two words everywhere: All settings.
5. **Quiet colour.** The window is neutral grey. Three colours carry meaning and nothing else may use them: white
   for the hand and the main action, yellow for an AI, red for danger and for sound over the target (section 2.4).
   Kinds of clips have a quiet tint.
6. **One word for one thing.** A thing has one name in every place (section 9). A key has one meaning (section 10).
7. **The hand always wins.** An AI is never able to lock the person out. An edit by the person inside a part that
   an AI holds takes that part back, at once and without a question.
8. **Nothing goes without a sign.** When a row, a step or a hint does not fit, the window says so ("4 more") or
   keeps the thing that matters and cuts another. Nothing that warns is ever cut.
9. **Keys tell the truth.** A hint shows a key only if that key works at that moment. Keys are read from the key
   set in use, never written as fixed text.
10. **Numbers are true.** Every count, length and level on screen is worked out from the film. Made-up data used
    for pictures and tests must add up as well.

## 2. Tokens

The values below are those of `docs/design/tokens.css`. The name in the first column is the name in that file
without the two dashes. The name in the code is the same word with an underscore where the file has a dash or a
join (`onsolid` is `on_solid`, `k-picture-bg` is `kind.picture.bg`), see 2.10.

### 2.1 Colour

Surfaces are neutral greys only (red, green and blue are equal).

| Token | Dark | Light | Used for |
|---|---|---|---|
| `stage` | `#0c0c0c` | `#e8e8e8` | Behind the picture, the top bar, both sides |
| `bg` | `#151515` | `#f3f3f3` | Film strip, timeline, a tool in the place of the timeline, bottom line |
| `lane` | `#1a1a1a` | `#ebebeb` | A track |
| `blk` | `#232323` | `#dfdfdf` | A clip without a kind, a clip when the setting is "Thin edge only" |
| `raise` | `#262626` | `#d6d6d6` | Field, quiet button, the row or segment that is chosen |
| `hover` | `#333333` | `#c9c9c9` | Under the pointer, pressed |
| `pop` | `#1f1f1f` | `#fbfbfb` | Open list, menu, sheet |
| `drop` | `#161616` | `#efefef` | A place to drop footage |
| `line` | `#2a2a2a` | `#cfcfcf` | Thin divider |
| `line2` | `#3a3a3a` | `#b8b8b8` | Stronger divider, edge of a field or a segmented control, outline of a planned clip, tick |
| `text` | `#efefef` | `#171717` | Text |
| `dim` | `#b0b0b0` | `#4c4c4c` | Second text: labels of rows, hints, names of things not chosen |
| `faint` | `#929292` | `#595959` | Weakest text: units, counts, keys, placeholders. Never on `hover` or `line2` |
| `w1` | `#c9c9c9` | `#4a4a4a` | Wave of a voice clip, bar of a level display |
| `w2` | `#8f8f8f` | `#6b6b6b` | Wave of a music clip |
| `w3` | `#747474` | `#777777` | Wave of a sound clip |
| `hand` | `#ffffff` | `#111111` | Playhead, selection, focus |
| `solid` | `#f2f2f2` | `#1a1a1a` | The main action, the person's half of the control switch |
| `onsolid` | `#111111` | `#ffffff` | Text on `solid` |
| `onsolid2` | `#4d4d4d` | `#c4c4c4` | Key on `solid` |
| `edge` | `rgba(0,0,0,.62)` | `rgba(255,255,255,.9)` | 1 px around `hand` where it lies on footage |
| `focus` | same as `hand` | same as `hand` | Focus outline |
| `aibg` | `#ffd426` | `#ffd426` | Fill, line and mark of an AI |
| `onai` | `#191300` | `#191300` | Text on `aibg` |
| `onai2` | `#5a4a00` | `#5a4a00` | Key on `aibg` |
| `ai` | `#ffd426` | `#6b4e00` | Text of an AI on window surfaces |
| `aiedge` | `#141000` | `#5c4300` | 1 px dark edge of an AI line or mark. Dark: where it lies on footage. Light: everywhere |
| `aiweak` | `#8c7620` | `#b79a2e` | Line of an AI that is paused |
| `onfull` | `#ffffff` | `#171717` | Text on a full kind colour |
| `scrim` | `rgba(0,0,0,.80)` | the same | Small label that lies on a frame |
| `onscrim` | `#f2f2f2` | the same | Text on `scrim` |
| `black` | `#000000` | the same | Behind a frame, letterbox |
| `peak` | `#f0705e` | `#c8402c` | Red: sound over the target, danger. Never text |

### 2.2 Kinds of clips

A clip has one of seven kinds. Each kind has an edge colour, a quiet tint and a full colour.

| Kind | Dark edge | Dark tint (`-bg`) | Dark full | Light edge | Light tint | Light full |
|---|---|---|---|---|---|---|
| `picture` | `#6fa6c7` | `#1b272e` | `#135f83` | `#1c719a` | `#ccdce6` | `#8ec6e7` |
| `title` | `#a594c7` | `#27232f` | `#604b83` | `#725b9a` | `#dbd6e6` | `#c5b3e8` |
| `caption` | `#c38ba5` | `#2e2127` | `#7d415f` | `#934f71` | `#e5d4db` | `#e4aac4` |
| `look` | `#8c9dce` | `#212530` | `#45558a` | `#5365a3` | `#d3d9e8` | `#abbcef` |
| `voice` | `#78ad8a` | `#1d2821` | `#266741` | `#307a4f` | `#ceded3` | `#97cda9` |
| `music` | `#62adad` | `#182928` | `#006768` | `#007a7b` | `#c9dedd` | `#82cdcd` |
| `sound` | `#94a773` | `#23271b` | `#4d6023` | `#5c732d` | `#d6dccc` | `#b3c792` |

No kind is yellow or orange. Those belong to the AI.

The setting "Clips" in Settings, Look and size, has three choices:

- **Quiet tint** (the default): the clip is filled with the tint and has a 2 px edge in the edge colour at its left.
- **Thin edge only**: the clip is filled with `blk` and has the same 2 px edge.
- **Full colour**: the clip is filled with the full colour and its text is `onfull`.

### 2.3 Contrast, by calculation

Rules. Text has at least 4.5 to 1 against the surface under it. A mark that is not text and that carries meaning
(playhead, selection, focus, an AI line, a level bar, the red mark) has at least 3.0 to 1. The numbers below are the
output of `python3 docs/design/contrast.py`.

Allowed pairs. `text`, `dim` and `faint` on `stage`, `bg`, `lane`, `pop`, `blk`, `raise` and on every kind tint.
`ai` on the same six surfaces. `text`, `dim` and `ai` on `hover`. `onsolid` and `onsolid2` on `solid`. `onai` and
`onai2` on `aibg`. `onfull` on a full kind colour. `onscrim` on `scrim`. Nothing else.

**Dark, text on the resting surfaces**

| | stage `#0c0c0c` | bg `#151515` | lane `#1a1a1a` | pop `#1f1f1f` | blk `#232323` | raise `#262626` |
|---|---|---|---|---|---|---|
| `text` | 17.01 | 15.88 | 15.14 | 14.33 | 13.67 | 13.16 |
| `dim` | 9.02 | 8.42 | 8.03 | 7.60 | 7.25 | 6.98 |
| `faint` | 6.29 | 5.87 | 5.59 | 5.30 | 5.05 | 4.86 |
| `ai` | 13.69 | 12.78 | 12.18 | 11.54 | 11.00 | 10.59 |

**Light, text on the resting surfaces**

| | stage `#e8e8e8` | bg `#f3f3f3` | lane `#ebebeb` | pop `#fbfbfb` | blk `#dfdfdf` | raise `#d6d6d6` |
|---|---|---|---|---|---|---|
| `text` | 14.63 | 16.16 | 15.04 | 17.32 | 13.45 | 12.34 |
| `dim` | 7.01 | 7.74 | 7.20 | 8.30 | 6.44 | 5.91 |
| `faint` | 5.72 | 6.31 | 5.88 | 6.77 | 5.26 | 4.82 |
| `ai` | 6.31 | 6.97 | 6.49 | 7.47 | 5.80 | 5.32 |

The lowest text contrast in the window is 4.82 (light, `faint` on `raise`). In dark it is 4.86 (the same pair).

**Text on the tint of a kind, and the edge of the kind as a mark**

| Kind | Dark `text` | Dark `dim` | Dark `faint` | Dark edge on tint | Dark edge on `lane` | Light `text` | Light `dim` | Light `faint` | Light edge on tint | Light edge on `lane` |
|---|---|---|---|---|---|---|---|---|---|---|
| picture | 13.27 | 7.04 | 4.90 | 5.78 | 6.59 | 12.76 | 6.11 | 4.99 | 3.85 | 4.54 |
| title | 13.35 | 7.08 | 4.93 | 5.60 | 6.35 | 12.61 | 6.04 | 4.93 | 4.02 | 4.79 |
| caption | 13.40 | 7.10 | 4.95 | 5.54 | 6.26 | 12.61 | 6.04 | 4.93 | 4.11 | 4.90 |
| look | 13.31 | 7.06 | 4.92 | 5.71 | 6.49 | 12.69 | 6.08 | 4.96 | 3.95 | 4.69 |
| voice | 13.26 | 7.03 | 4.90 | 5.91 | 6.75 | 12.82 | 6.14 | 5.01 | 3.73 | 4.38 |
| music | 13.17 | 6.98 | 4.87 | 5.84 | 6.71 | 12.79 | 6.12 | 5.00 | 3.68 | 4.33 |
| sound | 13.26 | 7.03 | 4.90 | 5.83 | 6.66 | 12.78 | 6.12 | 4.99 | 3.79 | 4.46 |

**Full colour** (`onfull` on the full colour of the kind, in the order of the table above): dark 7.02, 7.42, 7.52,
7.19, 6.78, 6.69, 6.97. Light 9.72, 9.38, 9.26, 9.54, 9.92, 9.87, 9.82.

**Under the pointer.** The surface becomes `hover`. `text` on `hover` is 10.99 in dark and 10.83 in light, `dim` is
5.83 and 5.19, `ai` is 8.84 and 4.67. `faint` on `hover` would be 4.06 and 4.23, which is under the rule, so text
that is `faint` at rest is drawn `dim` while the pointer is over its row.

**Fixed pairs**

| Pair | Dark | Light |
|---|---|---|
| `onsolid` on `solid` | 16.87 | 17.40 |
| `onsolid2` on `solid` | 7.55 | 9.98 |
| `onai` on `aibg` | 12.96 | 12.96 |
| `onai2` on `aibg` | 6.09 | 6.09 |
| `stage` on `hand` (the person's note on the timeline) | 19.56 | 15.41 |
| `text` on `drop` | 15.74 | 15.59 |
| `dim` on `drop` | 8.34 | 7.47 |
| `onscrim` on `scrim` over a white frame | 11.29 | 11.29 |
| `onscrim` on `scrim` over a black frame | 18.76 | 18.76 |

**Marks that are not text** (the lowest value over `stage`, `bg`, `lane` and `blk`)

| Mark | Dark | Light |
|---|---|---|
| `hand`: playhead, selection, focus | 15.72 | 14.17 |
| `peak`: the red mark | 5.38 | 3.73 |
| `peak` on `pop` and `raise`, the lower | 5.18 | 3.42 |
| `w1`: bar of a level display | 9.49 | 6.65 |
| `aibg`: line and mark of an AI | 11.00 | not used alone, see below |
| `aiweak`: line of a paused AI | 3.54 | not used alone, see below |
| `aiedge` on the window surfaces | not needed | 6.98 |
| `aiedge` on `aibg` | 13.31 | 6.51 |

In light the yellow is close to the surfaces (1.29 on `bg`) and so is `aiweak` (2.47). That is why in light every
AI line and mark, paused or not, is drawn with its 1 px `aiedge`, which carries it at 6.98. On footage the yellow
can be as low as 2.1 to 1 (on a pale dune), in dark as well, which is why on footage the edge is always drawn, inside
and outside the line.

**The wave of a sound clip** is the content of the clip, as the small pictures are the content of a picture clip.
It is not held to the rule for marks. The three greys order the kinds: voice strongest, sound weakest.

| Wave on the tint of its kind | Dark | Light |
|---|---|---|
| voice, `w1` | 9.20 | 6.34 |
| music, `w2` | 4.68 | 3.80 |
| sound, `w3` | 3.26 | 3.19 |

**Steps between surfaces** are told apart by place and are not held to a rule: `bg` on `stage` 1.07 (light 1.10),
`lane` on `bg` 1.05 (1.07), `blk` on `lane` 1.11 (1.12), `raise` on `stage` 1.29 (1.19), `raise` on `bg` 1.21 (1.31),
`hover` on `raise` 1.20 (1.14), `line` on `bg` 1.27 (1.40), `line2` on `bg` 1.61 (1.79). Because a field on `stage`
differs from it by only 1.29 (1.19), every field, segmented control and quiet button that lies on `stage` or `bg`
has a 1 px inner edge in `line2`.

**Switched off.** A control that cannot be used is drawn whole at an opacity of 0.4 (`o-off`). `dim` on `stage`
then reads 2.35 (light 1.90). This is allowed only for controls that cannot be used, and each has a tip that says
why.

### 2.4 Where the three strong colours are allowed

**White** (`solid` with `onsolid`; black in light) means two things and no third.

1. The main action of a place: the one thing Enter does there, or the one thing the place is for. There is at most
   one white button on the screen at a time. In the plain frame it is Export in the top bar. When a tool, a view or
   a sheet has its own main action ("Export now", "Track on", "Add at the playhead", "Open scene", "Play what
   changed", "Hand over", "Give it", "Allow once", "Start"), that button is white and Export in the top bar is
   drawn quiet (`raise` with `text`), still enabled.
2. The person's half of the control switch in the top bar while the person edits ("You edit"). It uses the same
   white on purpose: the person is the main actor.

A chosen segment, a chosen row, a chosen tab and a switch that is on are never white. They are `raise` with `text`.
White as a line (`hand`) is the playhead, the selection and the focus.

**Yellow** (`aibg`, `ai`) means an AI and nothing else. It is allowed in exactly these places:

| Place | Form |
|---|---|
| The AI's half of the control switch | While it edits or asks: filled `aibg` with `onai`. While paused: `ai` text and a 1 px `ai` edge, no fill. When it is done: `ai` text only |
| The tab that names the AI over the part it holds, on the timeline | Filled `aibg` with `onai`, 18 high. While paused: `pop` with `ai` text and a 1 px `ai` edge |
| The line over the part it holds, on the timeline, on the strip and in the whole-film view | 2 px line and corner marks of 11 px. While paused: `aiweak` |
| The AI's place in time, on the timeline and on the strip | 2 px line with a tab ("Claude, now") |
| A clip the AI made or changed | A square mark of 7 px, 5 px in from the top left corner of the clip |
| The clip the AI edits at this moment | 2 px outline, with `aiedge` inside and outside when it lies on small pictures |
| The step the AI is at, in the right side; or the one row there that names the AI above the settings of a selection | A square of 8 px before it. Only one of the two shows at a time |
| The AI's own words: its answer to a note, its question in the right side, its reasons in the Since list | Text in `ai` on `pop` or `stage`, never a fill |
| A choice in the Since list that the AI was not sure about | A square of 8 px before it |

Nothing else is yellow. A clip the AI only plans is an outline in `line2`. The small picture of what the AI edits
has a label on `black`, no yellow. No yellow is filled inside the picture.

**Red** (`peak`) is a mark, never text and never a fill behind text. It is allowed in exactly these places:

| Place | Form |
|---|---|
| A level display or a meter: sound above 0 dBFS or above the limit that is set | The end of the bar, and a tick of 2 px that holds for 3 s |
| The loudness curve in Sound: the stretches above the target | Those stretches of the line |
| A file that is missing | A dot of 8 px before its name, in the footage list, on the clip and in the export check |
| An export or a job that failed | A dot of 8 px before its line |
| A button that deletes for good or overwrites a file, inside its sheet | A 1 px edge in `peak` and a dot of 8 px before the label. The label stays `text` |
| The dot of a recording that runs | A dot of 8 px |

Something that only asks for a look (a weak stretch of a track, black frames found before export, a low level) is
not red. It is drawn in `text` with the words that say what it is.

### 2.5 Type

One family in the window: **Geist**, in the weights 400, 500 and 600. **Geist Mono**, 400 and 500, is for numbers
and timecodes only.

| Token | Size / line | Weight | Used for |
|---|---|---|---|
| `label` | 12 / 16 | 400 | Clip names, track names, keys, units, hints. Nothing in the window is smaller |
| `body` | 13 / 18 | 400 | The default: rows, lists, menus, buttons (500) |
| `field` | 14 / 20 | 400 | The field "Do or find anything", search fields |
| `title` | 15 / 22 | 600 | Title of a side, of a tool, of a sheet |
| `time` | 20 / 24 (18 / 24 in a small window) | Mono 500 | The timecode under the picture |
| `display` | 28 / 34 (24 / 30) | 500 | Start page and empty film only |
| `cliptitle` | 20 (16) | 500 | The text of a title clip on the timeline |

Rules.

- Geist Mono is used for: a timecode, a length, a count, a level, and the value of a number field with its unit
  ("108 %", "-7.4 dB", "24 fps", "0, -24"). All mono numbers use tabular figures. A phrase that only begins with a
  number ("26 in 7 groups") is Geist.
- Geist is used for everything else, also for: names of keys ("Ctrl K", "Shift H"), file names, addresses, names of
  models, values that are words ("Rec. 709"), and the text of title clips on the timeline. The font a title uses in
  the film is seen in the picture, not on the timeline.
- The file has a token `serif` and a letter spacing `ls-num`. The window uses neither (sections 12 and 13).
- Text is never set in capitals by the program. A label starts with a capital letter and has no full stop. A value
  that is a word starts with a capital letter ("Off", "Each scene").
- A name that does not fit ends in an ellipsis and its tip shows it whole. Names in cards may take two lines.

### 2.6 Space and sizes

Spacing steps: 2, 4, 6, 8, 12, 16, 20, 24, 32, 40, 56. No other distance is used between things.

There are two sets of sizes. The **small** set is used when the window is lower than 900 or narrower than 1400, the
**normal** set otherwise. The setting "Size" in Settings, Look and size, can fix one set: "Compact" (always small),
"By the window" (the default), "Roomy" (always normal).

| Token | Normal | Small | What |
|---|---|---|---|
| `margin` | 20 | 16 | Window edge to content |
| `gap-side` | 24 | 20 | Picture to a side |
| `h-top` | 44 | 40 | Top bar |
| `h-transport` | 40 | 36 | The time row under the picture |
| `h-strip` | 58 | 52 | The strip with the whole film |
| `h-timeline` | 372 | 292 | The timeline at rest |
| `h-timeline-min` | 260 | 228 | The least height of the timeline, and its height in the large picture |
| `h-timeline-tall` | 420 | 356 | The second resting height of the timeline |
| `h-timeline-empty` | 248 | 224 | The timeline of a film with nothing in it |
| `h-timeline-tallfilm` | 338 | 262 | The timeline beside a picture that is taller than wide |
| `h-bar` | 48 | 44 | Bottom line |
| `w-head` | 132 | 124 | Names of groups and tracks |
| `w-field` | 560 | 420 | The field "Do or find anything" |
| `w-side-min` | 224 | 200 | The least width of a side |
| `w-side-max` | 320 | 320 | The greatest width of a side |
| `w-column` | 380 | 320 | Right column of the whole-film view |
| `h-row` | 28 | 24 | One setting, one row of a list |
| `h-btn` | 28 | 26 | Button, icon button, a tab of the left side |
| `h-btn-lg` | 32 | 28 | Button of the top bar and the time row |
| `h-field` | 32 | 30 | Field |
| `h-switch` | 30 | 28 | The control switch |
| `icon`, `icon-sm` | 18, 16 | 18, 16 | Icons, stroke 1.6 |
| `w-meter`, `h-meter` | 104, 4 | 104, 4 | One bar of the level display |
| `h-ruler` | 26 | 22 | Ruler of the timeline |
| `gap-track` | 6 | 4 | Between two groups |
| `h-t-caption` | 24 | 20 | A caption lane |
| `h-t-title` | 28 | 22 | A title lane |
| `h-t-look` | 22 | 18 | A look lane |
| `h-t-picture` | 96 | 74 | A picture lane: small pictures and the name line |
| `h-t-name` | 20 | 18 | The name line of a picture clip |
| `h-t-voice` | 46 | 34 | A voice lane |
| `h-t-music` | 42 | 30 | A music lane |
| `h-t-sound` | 36 | 26 | A sound lane |
| `h-t-fold` | 22 | 20 | A folded group drawn as a line |
| `h-t-open` | 26 | 22 | The head of an open group, and a track drawn as a row |
| `h-t-empty` | 8 | 6 | Empty tracks |
| `h-strip-frame` | 30 | 26 | Small pictures in the strip |
| `mark` | 7 | 7 | The AI mark on a clip |
| `mark-step` | 8 | 8 | Square before a step, dot before a line |
| `h-tab` | 18 | 18 | Name tab on the timeline |
| `h-name` | 18 | 18 | One line of a name under a small picture |
| `h-note` | 22 | 22 | A note on the timeline, a chip, the label of the small picture |
| `h-cap` | 24 | 24 | Label on a picture |
| `h-tip` | 26 | 26 | The number beside the pointer during a drag, a tip |
| `h-caret` | 17 | 17 | Text cursor |
| `h-level` | 3 | 3 | Level line of a sound group |
| `h-source` | 3 | 3 | Line that shows which part of a source is used |
| `h-area` | 72 | 72 | A field with room for a few lines |
| `pad-picture` | 8 | 6 | Above the picture |
| `gap-two` | 8 | 6 | Between the two frames of a trim |
| `h-two-label` | 30 | 24 | Name line above each of the two frames |
| `h-two-foot` | 28 | 22 | Source line of each of the two frames |
| `w-inset` | 232 | 170 | Small picture of what an AI edits |
| `gap-rows` | 10 | 6 | Between groups of rows in a side |
| `pad-side-end` | 10 | 6 | A side stops this far above the strip |
| `w-chapter` | 112 | 92 | Column of chapter names in the whole-film view |
| `h-scene-foot` | 62 | 52 | Name line and sound under a scene |
| `pad-map`, `gap-map` | 20, 36 | 14, 24 | Above the chapters; between the chapters and the column |
| `h-list`, `w-list-thumb`, `h-list-thumb` | 44, 76, 32 | 36, 62, 26 | A list row with a small picture |
| `w-start`, `h-start-box`, `gap-start`, `h-start-all` | 960, 176, 48, 716 | 880, 148, 32, 640 | Start page |
| `w-pop` | 540 | 500 | The hand-over sheet |

A thing that can be clicked is at least 24 wide and 24 high, with one exception: the grips of a clip (5.7).

### 2.7 Radius, lines, shadows

| Token | Value | Used for |
|---|---|---|
| `r-clip` | 3 | Clips, frames, small pictures |
| `r-sel` | 4 | Selection outline, chip, label on a picture |
| `r-btn` | 6 | Buttons, a value being typed, a row under the pointer |
| `r-field` | 8 | Fields, the control switch, a place to drop |
| `r-pop` | 10 | Menu, open list, sheet |
| `bw` | 1 | Divider, edge |
| `bw-focus` | 1.5 | Focus outline |
| `bw-sel` | 2 | Selection, playhead, AI line, edge of a kind |
| `shadow-pop` | `0 8px 26px rgba(0,0,0,.55)`, light `.22` | Menu, open list, sheet |
| `shadow-float` | `0 1px 5px rgba(0,0,0,.5)`, light `.28` | Tip, the small picture, a thing being dragged |

Shadows are only on things that lie over the picture or the timeline. Nothing else has a shadow. There are no
gradients in the frame.

### 2.8 Icons

Icons are the Tabler outline set in `crates/vv-desk-base/assets/icons`, drawn at 18 (16 in rows and tabs) with a
stroke of 1.6, in the colour of the text beside them (`dim` at rest, `text` when chosen). The window's own drawn
buttons (close, larger, smaller) use `win-close`, `win-max`, `win-min`. One icon is new: three lines, for the menu
button. An icon never stands alone without a tip that names it and its key.

### 2.9 Motion

| Token | Value | Used for |
|---|---|---|
| `t-fast` | 120 ms | A side opens or closes, a list or a menu opens, a tool takes the place of the timeline: a fade only |
| `t-page` | 180 ms | The whole-film view, Settings and the start page come and go: a fade only |
| `ease` | `cubic-bezier(.2,0,0,1)` | Both |

Regions change size at once and their content fades in. Heights and widths are not animated (section 12). The
playhead, a drag, a level display and the picture never wait for an animation. With "Less motion" on (Settings,
Look and size) every fade is 0 ms.

### 2.10 Names in the code

`crates/vv-desk-base/src/theme.rs` holds one struct `Theme` with a dark and a light value, and one struct of sizes
with a normal and a small value. Field names are the token names with underscores: `stage`, `bg`, `lane`, `blk`,
`raise`, `hover`, `pop`, `drop`, `line`, `line2`, `text`, `dim`, `faint`, `wave` (three), `hand`, `solid`,
`on_solid`, `on_solid2`, `edge`, `focus`, `ai_bg`, `on_ai`, `on_ai2`, `ai`, `ai_edge`, `ai_weak`, `kind` (seven, each
with `edge`, `bg`, `full`), `on_full`, `scrim`, `on_scrim`, `black`, `peak`.

Ninety-one files use the names of version 0.1.0. Those names stay as aliases until the part that uses them has been
rebuilt, so that the program compiles at every step. A test counts their uses and its ceilings only go down.

| Name in 0.1.0 | Alias of | Note |
|---|---|---|
| `window`, `well` | `stage` | |
| `panel` | `bg` | |
| `raised`, `selected` | `raise` | |
| `menu` | `pop` | |
| `hover`, `pressed` | `hover` | |
| `line` | `line` | |
| `text` | `text` | |
| `soft` | `dim` | |
| `muted`, `faint` | `faint` | |
| `accent`, `selection`, `playhead` | `hand` | The blue accent and the red playhead are gone |
| `primary` | `solid` | |
| `on_primary`, `on_accent` | `on_solid` | |
| `good` | `dim` | Green is gone. A state is said in words |
| `warn` | `text` | Amber is gone. A state is said in words |
| `danger` | `peak` | Only as a mark (2.4) |
| `on_danger` | `on_solid` | Until `Look::Danger` is redrawn as 2.4 says |
| `scrim`, `shadow` | `scrim`, the colour of the shadows | |
| `TEXT_XS` (11) | `label` (12) | Then removed. 10 px text in four places is removed with it |
| `TEXT` (12), `TEXT_MD` (13), `TEXT_LG` (15) | `label`, `body`, `title` | |
| `TEXT_XL` (20) | `display` (28) | Page headings exist only on the start page and in an empty film |
| `ROW` (28) | `h-row` | 24 in the small set |
| `RADIUS_SM` (6), `RADIUS` (8), `RADIUS_LG` (12) | `r-btn`, `r-field`, `r-pop` (10) | |
| `ClipColor`, `Theme::clip()`, `LABELS` | `kind` | A clip is coloured by its kind. The label of a clip keeps its number in the film file and has no colour (section 14) |
| `.small()` buttons of 22 | `h-btn` | 249 uses. No button is lower than 24 |

## 3. The frame

### 3.1 Regions

From top to bottom, in every state of a film that is wider than tall:

| Region | Surface | Height | Holds |
|---|---|---|---|
| Top bar | `stage` | `h-top` | Mark and film with its path and state; the control switch; undo, redo, menu, Export |
| Stage | `stage` | what is left | Left side, the picture with the time row under it, right side |
| Strip | `bg` | `h-strip` | The whole film to scale |
| Timeline | `bg` | `h-timeline`, or what the person dragged | The timeline, or the tool that has taken its place |
| Bottom line | `bg`, 1 px `line` above | `h-bar` | Hints, the field "Do or find anything", the level display |

The stage holds three things side by side: the left side (lists), the picture, the right side (settings). The time
row belongs to the picture and is the last `h-transport` of the stage, directly above the strip.

There are no other regions. There is no tool bar above the timeline, no second clock in the track names, no tab
row, no status bar, no chat column. A film that is taller than wide uses the layout of 3.12.

### 3.2 The sums

All of the frame is one pure function, `frame::regions(width, height, shape of the film, state)`. It has no other
input. State is: height of the timeline, which sides are open, whether two frames are shown.

Words used: `W`, `H` the window; `a` the width of the film divided by its height; tokens as in 2.6.

1. **Set of sizes.** Small when `H < 900` or `W < 1400`, unless the setting "Size" fixes one.
2. **Resting height of the timeline.** `T0 = h-timeline`, but not more than
   `H - h-top - h-bar - h-strip - h-transport - pad-picture - 200` (the picture keeps 200) and not less than
   `h-timeline-min`.
3. **Width of a side.** It is worked out once from the resting frame and does not depend on the present height of
   the timeline. With `S0 = H - h-top - h-bar - T0 - h-strip`:
   the resting picture is `ph = S0 - h-transport - pad-picture` high and `pw = round(ph * a)` wide, but not wider
   than `W - 2 * (margin + w-side-min + gap-side)`, in which case `pw` is that width and `ph = round(pw / a)`.
   `side = min(w-side-max, round((W - pw) / 2) - gap-side - margin)`.
   Both sides have this width. It changes only when the window or the shape of the film changes.
4. **The stage now.** `S = H - h-top - h-bar - T - h-strip`, where `T` is the present height of the timeline.
5. **The picture box.** It starts at `margin + side + gap-side` from the left where the left side is open, and at
   `margin + 36` where it is closed (36 is the button that brings the side back, 28, and 8 of air). The same holds
   at the right. Its height is `S - h-transport - pad-picture`.
6. **The picture.** As high as the box; `round(height * a)` wide; if that is wider than the box, as wide as the box
   and `round(width / a)` high. It is centred in the box from left to right. It **stands on the time row**: its
   lower edge is the upper edge of the time row. Free room, if there is any, is above it.
7. **Two frames** (a trim, 5.7). Each is `floor((box width - gap-two) / 2)` wide and `round(width / a)` high, but
   not higher than `box height - h-two-label - h-two-foot`, in which case the height is that and the width follows.
   The pair is centred from left to right and stands on the time row. Above each frame are its name line
   (`h-two-label`) and, under that, its source line (`h-two-foot`).
8. **The time row** is as wide as the picture box and `h-transport` high. Its upper edge is at
   `h-top + S - h-transport`. It does not move when the picture changes size or two frames appear.
9. **The sides** start at `h-top + pad-picture` and end `pad-side-end` above the strip.
10. **The timeline** can be dragged by its upper edge (the lower edge of the strip moves with it) between
    `h-timeline-min` and the height that leaves the picture 200 high. A double click on that edge switches between
    `h-timeline` and `h-timeline-tall`. The height is kept for each film.

The distance between the picture, or the two frames, and the time row is 0 in every state.

### 3.3 The numbers for three windows

Worked out with the sums above. The tests of the frame hold the same numbers. All numbers are pixels. "Picture" is width x height, then the left and upper edge.

| State | 1680 x 1050 | 1366 x 768 | 1280 x 800 |
|---|---|---|---|
| Set of sizes | normal | small | small |
| Top bar, time row, strip, bottom line | 44, 40, 58, 48 | 40, 36, 52, 44 | 40, 36, 52, 44 |
| Timeline at rest; stage | 372; 528 | 292; 340 | 292; 372 |
| Time row, strip, timeline, bottom line begin at y | 532, 572, 630, 1002 | 344, 380, 432, 724 | 376, 412, 464, 756 |
| Film 2.39 to 1: side | 224 | 291 | 210 |
| Film 2.39 to 1: picture at rest | 1144 x 479 at 268, 53 | 712 x 298 at 327, 46 | 788 x 330 at 246, 46 |
| Film 16 to 9: side | 320 | 320 | 310 |
| Film 16 to 9: picture at rest | 853 x 480 at 414, 52 | 530 x 298 at 418, 46 | 587 x 330 at 346, 46 |
| Square film: side; picture | 320; 480 x 480 at 600, 52 | 320; 298 x 298 at 534, 46 | 320; 330 x 330 at 475, 46 |
| 2.39 to 1, trim: each frame | 568 x 238, left one at 268, 294 | 353 x 148 at 327, 196 | 391 x 164 at 246, 212 |
| 2.39 to 1, timeline dragged to the tall height (420, 356) | picture 1032 x 432 at 324, 52; sides stay 224 | 559 x 234 at 403, 46; sides stay 291 | 635 x 266 at 322, 46; sides stay 210 |
| 2.39 to 1, large picture (3.11): timeline; picture | 260; 1414 x 592 at 133, 52 | 228; 864 x 362 at 251, 46 | 228; 941 x 394 at 170, 46 |
| 16 to 9, large picture | 1052 x 592 at 314, 52 | 644 x 362 at 361, 46 | 700 x 394 at 290, 46 |
| 2.39 to 1, large picture, trim: each frame | 780 x 327, left one at 56, 317 | 628 x 263 at 52, 145 | 585 x 245 at 52, 195 |
| Film 9 to 16 (3.12): picture | 512 x 910 at 900, 52 | 361 x 642 at 769, 46 | 379 x 674 at 665, 46 |
| Film 9 to 16: left block; right side | 856 wide; 224 | 733 wide; 200 | 629 wide; 200 |

The least window is 1024 x 640. There the timeline rests at 262, the picture of a 2.39 to 1 film is 478 x 200 and a
side is 237 wide.

### 3.4 What gives way

When the window gets smaller, things give way in this order and in no other.

1. The small set of sizes replaces the normal set (below 1400 wide or 900 high).
2. The sides get narrower, down to `w-side-min`. They never get narrower than that while they are open.
3. The picture gets smaller, down to 200 high.
4. The timeline at rest gets lower, down to `h-timeline-min` (sum 2 in 3.2).
5. The window cannot be made smaller than 1024 x 640.

Inside a region, when its content does not fit:

- **Top bar.** The state word ("Saved") becomes a dot with a tip, then the name of the chapter leaves the path, then
  the name of the scene is cut with an ellipsis (its number stays), then the name of the film is cut. The switch,
  undo, redo, the menu button and Export never leave and are never cut.
- **Left side.** The list scrolls. Its head (3.6) never scrolls.
- **Right side.** Where the rows and the list of tools do not both fit (1366 x 768 and 1280 x 800), the list becomes
  one row of signs, 4 apart from the left edge: "All settings" and the five tools, each an icon button with its name and key as tip and as its
  name for a screen reader. The rows of settings then keep their places. They scroll if they still do not fit. "All
  settings" and the tools are fixed to the lower end of the side and never leave. While an AI edits, see 7.4 for its
  steps.
- **Time row.** Under 480 wide the three play buttons leave the centre and stand directly after the timecode. Under
  400 wide the length of the film is left out (it is also at the right end of the strip).
- **Bottom line.** Hints are cut from the end, one whole hint at a time, never in the middle. The sentence that says
  what the hand does is first and stays. The hint that ends or cancels what the hand does (Esc, Enter) is second and
  is the last hint to be cut. The level display never leaves.
- **A tool in the place of the timeline.** Its lists and columns scroll. A row that warns, the main button and the
  last row of a list that leads to more ("All formats and your own") are fixed and never scroll away (section 6).
- **Steps, rows and layers that are cut** always end with a row that counts the rest ("4 more") and opens it.

### 3.5 The top bar

Height `h-top`, surface `stage`. It is the drag area of the window: a drag on any part of it that is not a control
moves the window, a double click on such a part makes the window as large as the screen or restores it.

**Left**, from `margin`: the mark of V-O-U-Y (17 x 15, `text`), then the name of the film (`body`, 500). If the film
has chapters and scenes, the path follows: a `faint` chevron, the chapter under the playhead (`dim`), a chevron, the
number and name of the scene under the playhead (`text`). A film without scenes shows no path. After the path, 12
away, the state in `faint`: "Saved", "Saving" or "Not saved", and after it the name of a job that runs with its share
in mono ("Not saved. Light copies 40 %"). A job the person started is named before one that runs by itself. Whether
the film is saved is never left out for a job.

- If the film has more than one sequence, the name of the open one follows the name of the film after a comma
  ("Borrowed light, Trailer"); a click on it opens the list of sequences.
- A click on the name of the film opens the whole-film view (6.11) if the film has scenes. A click on a chapter opens it at that chapter. A
  click on the scene makes the timeline show that scene from its first to its last frame.
- F2 on the name of the film renames it in place.

**Centre**: the control switch (7.1), centred in the window, `h-switch` high.

**Right**, ending at `margin`: undo and redo (icon buttons, `h-btn-lg`, each with a tip that names what it will undo
or redo and the key), the menu button (three lines; it opens one menu with every command of the program in the
groups File, Edit, Clip, Mark, View, Tools, AI, Help, each row with its key), then Export (`h-btn-lg`, white as 2.4
says, label "Export", key Ctrl E in its tip).

On Linux and Windows the three window buttons (smaller, larger, close) follow Export after a gap of 12, each 28
wide, `dim`, `hover` under the pointer. On a Mac the three system buttons stand at the left and the mark starts 80
from the left edge; the Mac's own menu bar holds the same commands as the menu button.

Export is drawn off (2.3) while the film has no clip.

### 3.6 The left side

The left side holds seven lists. One is open at a time.

**Head.** A row of seven icon tabs, in this order, each `h-btn` high and 28 wide (24 in the small set), icon 16:

| Tab | Icon | Key | Holds |
|---|---|---|---|
| Footage | `photo-video` | Ctrl 1 | The files of the film: video, pictures, sound. Folders, search, "Add footage" |
| Titles | `typography` | Ctrl 2 | Titles and templates to put in the film |
| Effects | `effects` | Ctrl 3 | Effects, transitions and moves |
| Sound | `waveform` | Ctrl 4 | Music and sounds of this film, "Record a voice", "Read text aloud", "Make music" |
| Captions | `subtitles` | Ctrl 5 | Styles of captions; "Open Words" |
| Looks | `color-swatch` | Ctrl 6 | Looks: the person's own, those that come with the program, "From a file (.cube)" |
| Notes | `flag` | Ctrl 7 | Markers and notes in the order of time |

- The open tab is `raise` with a `text` icon. The others are `dim`, `hover` under the pointer.
- Each tab has a tip with its name and its key ("Titles  Ctrl 2"). Left and Right move between tabs when the row has
  the focus.
- The **name of the open list** (`title`) stands on its own line (22 high), 4 under the tabs, with the count of what
  the list holds after it in mono `faint` ("Footage 64"). So every name begins at the edge of the column, in a wide
  side and in a narrow one. The count is the number of things the list shows now, so it changes with a search.
- The pin (3.11) is the last thing in the row of tabs, at the right edge.

**Search.** Under the head, one search field (`h-field`), placeholder "Search" and the name of the list in lower
case ("Search footage"), the key of Search at its right end in `faint`. A list that holds twelve things or fewer has
no search field.

**The list.** Footage, Titles, Looks: cards in two columns (four in the tall layout), each a small picture with a
name line (`h-name`): name left, length right in mono `faint`. Effects, Sound, Captions, Notes: rows of `h-row`.
Sections of a list have a `dim` label line and fold. The list scrolls; the head and the search do not.

- A drag from a list into the picture or the timeline puts the thing in the film. Enter on a chosen thing adds it
  at the playhead. Space plays it in the picture while it is chosen; the label on the picture says "Trying:" and
  its name.
- Files dropped from the system land in Footage, wherever in the window they are dropped. Dropped on the timeline
  they are also put in the film at that place.
- The key of the open list closes the side. The key of another list opens that list.
- The lists Titles and Sound end with a row "The whole library" with its key (6.10).

Nothing in stage 1 names a script. A list for a script will be an eighth tab when scripts exist.

### 3.7 The picture and the time row

The picture is the film at the playhead on `black`. Its corners are square. Nothing is drawn over it except:

- what a tool shows there on request (path, mask, safe area, split), switched in the time row;
- a label on `scrim` in the upper left corner when the picture is not the film ("Trying: Chapter name", "Before");
- the small picture of what an AI edits (7.5), in the lower right corner, `w-inset` wide;
- the handles of the selected clip while the Selection tool is used and the pointer is over the picture.

Wheel over the picture with Ctrl zooms; "Fit" in the time row and Shift 1 fit it again. F shows it on the whole
screen with nothing else; F or Esc returns.

**The time row**, from the left edge of the picture box to its right edge:

| Place | Thing |
|---|---|
| Left | The timecode of the playhead (`time`, mono 500, `text`). A click or G makes it a field: type a timecode, Enter goes there, Esc restores. After it, 12 away, the length of the film in mono `dim` |
| Centre | One frame back, play or stop, one frame on: three icon buttons of `h-btn-lg`. They are centred on the picture box |
| Right | The switches a tool adds, at most two (section 6), then "Fit" (shows the zoom when it is not fit, "140 %"), then full screen |

The time row is the only place with a clock and with play buttons.

### 3.8 The right side

The right side shows the settings of what is selected. It has no tabs.

**Head.** The name of the selected thing (`title`), the pin at the right edge. Under it one line in `dim`: what it is
("osprey-0412.mov, 24 fps"). With several things selected: "3 clips". With nothing selected: the name of the film
and "Film settings".

**Rows.** Each row is `h-row` high: label left in `dim`, value right in `text`. A number is a number field (4.3).
The rows by kind of the selected thing, in this order, cut from the end when they do not fit:

| Selected | Rows |
|---|---|
| Picture clip | In, Out, Length, Size, Position, Rotation, Opacity, Speed |
| Title | In, Out, Length, Text, Font, Size, Position, Opacity |
| Caption | Start, End, Font, Size, Place, Words light up as spoken |
| Voice, music or sound clip | In, Out, Length, Level, Fade in, Fade out, Speed |
| Look | In, Out, Length, Strength |
| Camera clip | In, Out, Length, Camera, Sound from |
| A track | Name, Level or Opacity, Muted or Hidden, Locked |
| Several clips | The rows they share; a value that differs reads "Mixed" |
| Nothing | Format, Frames, Colour, Loudness |

Out is the last frame that is shown, so Length is Out less In plus one frame.

**The end of the side**, fixed to its lower end, after a `line`:

1. "All settings" with its key (F4).
2. The tools that open on the selected thing, one row each, name left and key right in `faint`, always in this
   order: Colour (F6), Sound (F7), Movement (F8), Masks and tracking (F11), Effects (Shift F4).
3. For a caption a row "Words" (F3) stands before them. For a camera clip a row "Cameras" (Shift C) stands before
   them.

A tool that has nothing to work on in the selected thing is drawn off, with a tip that says why ("A sound clip has
no colour"). The five rows never change their order or place. In a low window they are one row of signs (3.4). With nothing selected the five tools open on the
clip under the playhead and "All settings" shows the settings of the film. The row of the tool that is open is
`raise` with `text`; a click on it goes back to the timeline.

While a tool is open the rows above the end are that tool's settings for the selection (section 6). While an AI
edits, 7.4 says what the right side shows.

Ctrl 0 closes and opens the right side.

### 3.9 The strip

The strip shows the whole film from its first to its last frame across the width of the window less the margins,
in every state and under every tool. Height `h-strip`.

- Upper line: the names of the chapters (`label`, `dim`) at their places, and the length of the film in mono
  `faint` at the right end. A film without chapters shows only the length. A film without a clip shows nothing.
- Lower line: small pictures of the film to scale (`h-strip-frame`), one per stretch, with 1 px `line2` ticks at the
  borders of scenes.
- The view box: a 2 px `hand` outline (radius `r-sel`, 1 px `edge` inside and outside) around the stretch the
  timeline shows. A drag on the box scrolls the timeline. A drag on its left or right edge zooms. A click outside it
  moves the playhead there. The strip is the horizontal scroll bar of the timeline; there is no other.
- The playhead: a 2 px `hand` line.
- Marks: markers and notes as ticks of 6 px on the upper edge. What a tool points at (black frames found by the
  export check, weak stretches of a track) as 1 px `text` ticks.
- An AI: the 2 px line over the part it holds and its place in time, as on the timeline (7.3).
- Under a tool the view box shows the stretch the tool works on (the clip, the scene, or the whole film).

### 3.10 The bottom line

Height `h-bar`, surface `bg`, 1 px `line` above. Three things.

**Left: the hints.** From `margin` to 24 before the field. First a sentence in `dim` that says what the hand does
now ("Trim, the rest follows."), then hints: the key in `text` 500, the act in `dim`, 16 between hints.

- A hint shows a key only if that key works now. While the caret is in a text field, keys that would type a letter
  or a sign do not act (3.13), so no such key is shown. Each state has a second list of hints for the time the
  caret is in a field; section 10.3 gives both lists for every state.
- Keys are read from the key set in use. A command without a key has no hint.
- At rest, with nothing in hand, the sentence names what is selected and the hints are the three most used acts
  on it.

**Centre: the field** "Do or find anything", `w-field` wide, `h-field` high, centred in the window. It is described
in 4.5.

**Right: the level display.** It ends at `margin`. Two bars, one for left and one for right, each `w-meter` by
`h-meter`, 2 apart, `raise` as the empty bar and `w1` as the level. Before the bars, 12 away, one number in mono
`dim`: the highest peak of the last 3 s in dB ("-7.4 dB"). The bars never move.

- It is a meter, not a volume control. It has no speaker icon.
- When nothing plays each bar is a line of 1 in `line2` and there is no number.
- Above the limit the end of the bar is `peak` and a 2 px `peak` tick holds for 3 s (2.4). The number stays `dim`.
- A click on it opens the popover "Monitor volume": one slider from 0 to 100 %, typeable, and a switch "Mute"
  with its key. The monitor volume changes what the person hears, never the film.
- Its tip: "Level of what plays. Click for the monitor volume."

The start page has the bottom line too, without the level display.

### 3.11 Sides closed, the pin, the large picture

Each side can be closed on its own: the left side with the key of its open list, the right side with Ctrl 0, or
each with the same command in the menu. A closed side leaves one icon button of 28 in the upper corner of the stage
where its head began (`layout-sidebar` at the left, `layout-sidebar-right` at the right, `dim`), with a tip that names
it and its key ("Open the left side  Ctrl 1", "Open the right side  Ctrl 0"). While a side is closed the hints of
the resting state name the key that opens it.

The picture box grows into the room of a closed side (sum 5 in 3.2), so the picture and the two frames of a trim
get larger whenever their height allows.

**The large picture** (key `` ` ``, command "Large picture") is one act that makes room for the picture:

1. both sides close, except a side that is pinned;
2. every group of the timeline folds and the timeline takes `h-timeline-min`;
3. the picture box is then as wide as the window less the margins and the two buttons, and the picture fills it as
   far as its shape allows (3.3: 1414 x 592 in place of 1144 x 479).

The same key brings back the sides, the open groups and the height as they were. The hint line says "Large
picture." and names the key that leaves it and the keys of the sides.

**The pin** (icon `pin`, in the head of each side, a switch) keeps that side open in the large picture. A pinned
side is closed only by its own key.

### 3.12 A film that is taller than wide

When the film is taller than wide (`a < 1`) the picture stands at full height and the timeline moves beside it.

From the left: a **left block**, the **picture**, the **right side**. The right side is at the right edge, as in
every layout.

- The right side is `w-side-min` wide.
- The picture is `H - h-top - h-bar - h-transport - pad-picture` high and `round(height * a)` wide. Its right edge is
  `gap-side` left of the right side (or 36 from the margin when the right side is closed). The time row is under it,
  as wide as the picture, directly above the bottom line.
- The left block runs from `margin` to `gap-side` left of the picture. From top to bottom it holds the left side (as
  wide as the block, cards in four columns), the strip, and the timeline (`h-timeline-tallfilm`).
- When the left side is closed its room goes to the timeline.
- A tool needs a width of 800. Where the left block has less (1366 x 768, 1280 x 800), an open tool stands under the
  picture over the whole width, as in any other film (3.2). With "Back to the timeline" the picture is large again.
- The numbers for the three windows are in 3.3.

The room under a short list in the left side stays empty. The frame does not change with how much a list holds.

### 3.13 The focus, and keys while a text field is used

- One thing has the focus. It shows a `bw-focus` outline in `focus`, 2 outside its edge, only when the focus came
  by a key. A field shows the outline always while the caret is in it.
- Tab and Shift Tab move the focus through the region, in reading order, and stay in it: after the last thing comes
  the first. F6 is a tool key here, so regions are reached by their own keys: Ctrl 1 to 7 (left side), Ctrl 0 (right
  side), Ctrl K (the field), F5 (the timeline). Opened by its key, the right side takes the focus at its first value.
- **Space** plays and stops everywhere except while the caret is in a text field. It never presses a button.
- **Enter** presses the thing that has the focus. When nothing that can be pressed has it, Enter does the main
  action of the sheet, tool or view that is open, if it has one.
- **Esc** leaves what is open or in hand, innermost first: a value being typed (restored), a drag (cancelled), a
  menu, a popover or sheet (closed), the field (emptied, then left), the full-screen picture. Esc never leaves a
  tool and never changes who edits.
- **A key that would type** (a letter, a digit or a sign, alone or with Shift) acts as a command only while no
  text field holds the caret. This covers P, Shift H, Shift S, Shift C, `/`, `` ` ``, the tool keys and the camera
  keys 1 to 9. While the caret is in a field these keys type. Keys with Ctrl or Alt and the keys F1 to F12 work in
  a field as well. The code already binds keys this way (`Combo::types()` in `keymap.rs`).
- A list that has the focus takes Up, Down, Home, End and Enter. Otherwise those keys belong to the timeline.

## 4. Shared controls

Every control exists once, in `crates/vv-desk-base/src/ui/`. A panel never builds its own row, fold, button or
field. The six private rows and the two private folds of version 0.1.0 are replaced by the ones here.

States that every control has, unless its entry says otherwise:

| State | Looks |
|---|---|
| Rest | As its entry says |
| Under the pointer | Surface `hover` (or `raise` where the rest has no surface); `faint` text becomes `dim`; the pointer is the hand only on links, the arrow elsewhere |
| Pressed | `hover`, content 1 lower. No other effect |
| Focus by key | `bw-focus` outline in `focus`, 2 outside |
| Chosen or on | `raise` with `text`, weight 500 |
| Off (cannot be used) | Whole control at 0.4; no pointer change; a tip says why; Tab passes over it |
| Busy | The label stays; a busy mark (4.14) stands before it; the control does not take a second press |

### 4.1 Button

`button`, `icon_button`, `command_button`. Height `h-btn`, radius `r-btn`, label `body` 500, padding 12 at each side,
8 between icon and label. A button made from a command (`command_button`) takes its label, icon, key and tip from
the command.

| Look | Rest | Use |
|---|---|---|
| `Primary` | `solid` with `onsolid`; the key in `onsolid2` | The main action. At most one on the screen (2.4). While it is off it is drawn as `Soft` |
| `Soft` | `raise` with `text` | Every other button with a label |
| `Ghost` | No surface, `dim`; `raise` under the pointer | Icon buttons, buttons in rows |
| `Danger` | `raise` with `text`, 1 px inner edge `peak`, a `peak` dot before the label | Deletes for good or overwrites. Only inside a sheet |

The large form (`h-btn-lg`, padding 16) is used in the top bar and the time row. An icon button is square. A button
shows its key after its label when it is the main action of a sheet or a tool, and in two more places where the
key must be learnt at a glance: the control switch (7.1) and the buttons "Pause" and "Take back" (7.4). Elsewhere
the key is in the tip. Keys: Enter presses the button that has the focus. Space does not (3.13).

### 4.2 Field

`Field`, `search_field`. Height `h-field`, radius `r-field`, surface `raise` in the dark look and `pop` in the light
one, where a grey field looks switched off, 1 px inner edge `line2`, padding 12, text `field` (in a side: `body`, padding 8). Placeholder in `faint`. With the caret in it: `bw-focus` outline in
`focus`, caret `h-caret` high in `text`.

- A search field has no icon. Its placeholder is "Search" and the thing ("Search footage"). The key of Search stands
  at its right end in `faint` while it is empty. Typing filters at once. Esc empties it; a second Esc leaves it.
  Down moves into the results.
- A field with room for a few lines is `h-area` high and grows to six lines. Enter does the main action of its
  sheet, Shift Enter starts a new line.
- Keys in every field: the usual keys for moving, selecting, copying and pasting; Ctrl Z undoes typing inside the
  field while the caret is in it; Esc restores the text it had and leaves; Tab leaves and keeps.

### 4.3 Number field

`number`. A value in a row of settings. At rest it is plain text in mono `text`, right aligned, with its unit.

- **Drag** left or right on the value changes it (the pointer becomes the left-right arrow). Shift makes the drag
  ten times coarser, Ctrl ten times finer: Shift means larger steps everywhere. Esc during the drag restores.
- **Click** or Enter turns it into a field: surface `raise`, radius `r-btn`, `bw-focus` outline, the whole value
  selected. Enter keeps, Esc restores, Tab keeps and goes to the next value.
- **A digit, a sign or a dot** on a value that has the focus starts typing with it, so Tab, "50", Tab, "20" fills two
  values. The digits cut to no camera while a value has the focus.
- **Sums.** "+10", "-5", "*2", "/2" change the present value. A timecode field takes "+18" as frames and "1.5s" as
  seconds. A time is read as the ruler writes it: "1" is a second, "1:00" a minute, and four parts are hours, minutes,
  seconds and frames.
- **Up and Down** change the value by one step, with Shift by ten.
- **Double click on the label** sets the value back to its default. So does "Set back" in the menu of the row
  (right click).
- A value that is animated shows a small diamond before its label: filled when the playhead is on a keyframe,
  hollow otherwise. A click on it adds or removes a keyframe (Shift K).
- A value that several selected things do not share reads "Mixed" in `dim`. Typing sets it for all.
- A value outside its range is brought to the nearest allowed value on Enter, and the bottom line says the limit. No
  dialog.
- Units: a space stands before %, dB, LUFS, LU, s, fps, px, MB. No space stands before °.

### 4.4 Rows, sections, lists, cards, chips

- **`property_row`**: `h-row`; label left `dim`, value right. It is the only row for a setting. A row with a longer
  control (a segmented control, a fader) puts the control on the row and the label above it in `label` size.
- **`section`**: a label line in `dim` (`body` 500) with a chevron of 14 before it; a click or Enter folds and
  opens it; Left folds, Right opens when it has the focus. `gap-rows` above each section. No box, no line.
- **`list_row`**: `h-row` (with a small picture: `h-list`, picture `w-list-thumb` by `h-list-thumb`); name left,
  one fact right in mono `faint`. Chosen: `raise`. Up and Down move, Enter does the row's main act, a double click
  the same. Typing letters while a list has the focus jumps to the first name that starts with them.
- **`card`**: a small picture (radius `r-clip`) and a name line (`h-name`): name left, one fact right. Chosen: 2 px
  `hand` outline 1 outside the picture. Arrows move between cards. A file that is missing shows the `peak` dot
  before its name.
- **`chip`**: `h-note` high, radius `r-sel`, surface `hover`, text `label` 500. It names the thing a field speaks
  about ("Note at 00:19:47:00", "Spices, bowl"). Backspace in an empty field removes the chip (it deletes it).

### 4.5 The field "Do or find anything"

One field in the centre of the bottom line (`w-field`, `h-field`). It is the place to run any command by name, to
find anything in the film, and to write to an AI. Its key is that of the command "Do or find anything" (Ctrl K).

- Empty and without focus it reads "Do or find anything" in `faint` with its key at the right end.
- With the caret in it, a list opens upward (surface `pop`, radius `r-pop`, `shadow-pop`, as wide as the field, at
  most ten rows). Before anything is typed the list shows what was used last and, in an empty film, the three
  entries of 8.1.
- Typing filters: commands (with their keys at the right), then effects, titles and looks, then clips, footage,
  markers and notes, scenes and sequences, settings. Rows are grouped under `dim` label lines in that order. Up and Down choose,
  Enter does the chosen row, Esc empties, a second Esc leaves.
- A thing whose whole name was typed stands first, whatever its group. Every command and thing is also found by the
  other words people have for it ("split" finds "Cut at the playhead", "subtitles" finds "Make captions from speech").
- An effect, a transition, a title or a look in the list is put on the selection, as Enter in its own list does.
- In the empty field no row is chosen. Enter does nothing there until Down has chosen one.
- What was typed is gone when the field is left.
- A line that matches no command and ends with Enter is a request to the built-in AI. The last row of the list
  says so before Enter is pressed ("Ask Claude: " and the text), so nothing is sent by surprise.
- Ctrl J opens the field with the selection as a chip. `/` opens it with a chip "Note at" and the timecode (7.6).
- While the field has the caret the hints are those of the field: "Enter do it", "Up Down choose", "Esc leave".

### 4.6 Segmented control

`segmented`. A row of two to four choices, one chosen. Height `h-btn`, radius `r-btn`, 1 px inner edge `line2`, no
surface. The chosen segment is `raise` with `text` 500; the others are `dim`. It is never white. Left and Right
change the choice when it has the focus. Every choice has the same wording in every place it appears (section 9).

### 4.7 Switch and checkbox

- **`toggle`**: 28 wide, 16 high, radius 8. Off: `raise` with a `faint` knob of 12. On: `dim` track with a `text`
  knob. Enter or a click changes it. It is used for one setting that is on or off and acts at once.
- **`checkbox`**: 16, radius 4, 1 px `line2`; checked: `raise` with a `text` check. It is used only in lists where
  several things are picked before an action.

### 4.8 Menu

`open_menu`, `Item`, `submenu`, `select`. Surface `pop`, radius `r-pop`, `shadow-pop`, 1 px edge `line2`, padding 4.
A row is `h-row`, radius `r-btn`: label left, key right in `faint`, a chevron for a submenu. Under the pointer or
chosen by key: `raise`. A row that cannot be used is drawn off. A divider is 1 px `line` with 4 above and below.

Keys: Up, Down, Home, End; Right opens a submenu, Left closes it; Enter does the row; Esc closes; letters jump to
the first row that starts with them. A menu opens on press and takes the release on a row as the choice, so one
drag chooses.

A `select` is a value in a row that opens a menu of its choices; the chosen one has a check.

### 4.9 Popover and sheet

- **Popover** (`popover`): a small surface that belongs to the control that opened it and points at it (monitor
  volume, a colour, the parts of "Paste settings"). `pop`, radius `r-pop`, `shadow-pop`. A click outside or Esc
  closes it. It never has a title bar.
- **Sheet** (`dialog`, `form`): a surface for one decision (hand over, delete for good, film settings, a file that
  exists already). `pop`, radius `r-pop`, `shadow-pop`, 1 px edge `line2`, padding 20. A title (`title`), the
  content, and at the lower right the buttons: the main one `Primary` with its key, "Cancel" `Soft` before it. It
  hangs under the control that opened it, or is centred in the upper third of the window. The window behind stays
  as it is; it is not dimmed. Enter does the main action, Esc cancels. While a sheet is open, keys that would type
  do not act as commands.
- There is no dialog for something that can be undone. Those acts happen at once and say what they did in a
  message (4.12).

### 4.10 Tool head

The first row of every tool that takes the place of the timeline (section 6). Height 40 (34 in the small set),
surface `bg`. From the left: the name of the tool (`title`), 12 after it what it works on in `dim` (a clip, "6
tracks in 3 groups", "the whole film, 5:02"), then the tool's own choices (a segmented control or words of
`body`), then at the right end its facts or its one command, and last "Back to the timeline" in `dim` with its key.

### 4.11 Tip and key

- **`tip`**: appears 500 ms after the pointer rests on a control, at once when another tip was just shown. `solid`
  with `onsolid`, `h-tip` high, radius `r-btn`, `shadow-float`: the name of the control, then its key in
  `onsolid2`. One line; a second line in `onsolid2` only to say why a control is off. A control that has the focus
  by key shows its tip after 800 ms.
- **`key_cap`**: a key is written as its parts with a space between ("Ctrl K", "Shift F4", "Alt 1"), in Geist,
  `faint` at rest, `text` 500 in a hint. On a Mac: Cmd, Option, Control. It is read from the key set in use. A
  command with two keys shows the first.
- The number beside the pointer during a drag ("+18 frames", "108 %") is a tip that follows the pointer.

### 4.12 Message

`toast`. One line that says what happened, with at most one act ("Undo", "Show", "Open"). It appears above the
field in the bottom line, `pop`, radius `r-pop`, `shadow-float`, and leaves after 5 s or when the next act of the
person makes it stale. One at a time; a second one replaces the first. A message about something that failed
stays until it is closed and has the `peak` dot. There are no messages that only confirm what the person can see.

### 4.13 Empty places

`placeholder`, `empty`. An empty list or view says in one `dim` line what will be there and offers at most one
`Soft` button to fill it ("No looks of your own yet. Save one from Colour."). A place to drop is `drop` with a
dashed 1 px `line2` edge, radius `r-field`; while something is dragged over it the edge is 2 px `hand`.

### 4.14 Busy mark

A ring of 14, 1.6 stroke, a quarter of it in `text` and the rest in `line2`, one turn in 900 ms. With "Less motion"
it does not turn; three dots stand in its place. Work that takes more than 2 s shows its share in mono after its
name. Work that takes more than 10 s is a job: it appears as the state in the top bar (3.5) and can be stopped from
the menu.

### 4.15 Scrolling

`scroll_area`. A list scrolls by wheel, by two fingers and by the arrow keys when it has the focus. The bar is 4
wide, `line2`, radius 2, at the right edge; it shows only while the list scrolls or the pointer is over the list.
Where content goes on under an edge, the last 16 before that edge fade to the surface.

### 4.16 Slider and fader

A slider is used only where a hand wants to move while listening or looking: the monitor volume, a fader in Sound,
the split line of Before and Now. Track 2 high in `line2`, the part that is set in `dim`, knob 12 in `text`. Every
slider has its number beside it as a number field. Left and Right change it by one step, with Shift by ten.

### 4.17 Colour field

`color_field`. A square of 16 with radius 4 and a 1 px `line2` edge, then the value as text (`#1c1c1e`). A click
opens a popover with a field of colour, a hue line, the value as text and a dropper. Colours of the film are the
only colours in the window that do not come from the tokens.

### 4.18 Tabs

Tabs exist in one place only: the seven icon tabs of the left side (3.6). No other region has tabs. Parts of a
tool are chosen with a segmented control or with the words in its head.

## 5. The timeline

### 5.1 Parts

| Part | Size | Looks |
|---|---|---|
| Surface | the region | `bg` |
| Head column | `w-head` wide, from `margin` | Names of groups and tracks. It never scrolls sideways |
| Corner | head column by ruler | The count of tracks ("30 tracks", `label`, `dim`). It always reads the count of tracks. A click opens the menu of the timeline (5.10) |
| Ruler | `h-ruler` | Ticks in `line2`: 8 at a labelled time, 4 between. Labels in mono `faint`, starting 8 right of their tick. Short ticks never rise into the band of the labels. The ruler never scrolls up or down |
| Lanes | 5.3 | `lane`, one per group or track |
| Playhead | 2 wide | `hand` line over all lanes, with a head of 12 x 9 in the ruler. The label next to a tick starts 8 right of it, so the head never covers a label |
| In and Out | 2 high | `hand` line on the lower edge of the ruler between In and Out |
| Borders of scenes | 1 wide | `line2`, from the ruler through all lanes |

There is no tool bar above the timeline and no clock in the head column.

### 5.2 Groups

Tracks belong to seven groups by what they hold. The order from top to bottom is fixed:

**Captions, Titles, Looks, Pictures, Voice, Music, Sound.**

A group that has no track is not drawn. The head of a group shows a chevron of 14, the name, and the count of its
tracks in mono `faint`. The three sound groups also show a level line (`h-level` high, `w1` on `raise`; in silence a
line of 1 in `line`) and, while the film plays, the level in mono `faint`. If the lanes are too low for the level lines,
all three lose them together and keep the numbers.

A group is **folded** or **open**.

- **Folded**: one lane that shows what the tracks of the group show together. Pictures: at each time the clip that
  is seen. Titles, Captions, Looks: the clips as blocks; where two overlap, the upper one. Voice, Music, Sound: the
  sum of the waves, with the name of a clip where it sounds alone. Where more clips lie under the one that is shown,
  a count in mono `faint` stands at the right end of a block wider than 100 ("+2"). A click selects the clip that is shown, and
  it can be moved and trimmed there. A clip that lies under another is reached by opening the group.
- **Open**: a head line (`h-t-open`; chevron down, name in `text` 500), then one lane for each track. The head
  touches its first track.

Keys: Ctrl Right opens and Ctrl Left folds the group that holds the selection, or else the group under the
pointer. Ctrl Shift Right and Ctrl Shift Left open and fold all. A click on the chevron or a double click on the
name does the same for one group. Which groups are open is kept for each film.

### 5.3 Heights

Every lane has a **large** height by its kind and can be drawn smaller.

| Lane | Large | Smaller |
|---|---|---|
| Captions | `h-t-caption` | line `h-t-fold`; row `h-t-open` |
| Titles | `h-t-title` | the same |
| Looks | `h-t-look` | the same |
| Pictures | `h-t-picture`: small pictures and the name line | the same; no small pictures, the name line only |
| Voice | `h-t-voice` | the same; the wave only |
| Music | `h-t-music` | the same |
| Sound | `h-t-sound` | the same |
| Empty tracks | `h-t-empty` | |

Rules, in this order.

1. **All folded.** While every group is folded, each is drawn large if all fit the height of the timeline. If they
   do not fit, folded groups become lines one at a time in this order until the rest fits: Sound, Music, Looks,
   Captions, Titles, Voice, Pictures.
2. **One or more open.** As soon as a group is open, every folded group is a line.
3. **Tracks of an open group.** The first track is large, the others are rows. "Taller tracks" and "Lower tracks"
   move the group that holds the selection through three steps: all rows, the first large (the default), all large.
   The step is kept for each group of each film.
4. **Empty tracks** of an open group are `h-t-empty` high. Neighbours are drawn as one lane, and the head column
   says how many ("2 empty"). While something is dragged over it, an empty track opens to a row. A folded group
   does not show them.
5. **Gaps.** `gap-track` under the ruler and between groups while all are folded. 4 between any two lanes as soon as
   one group is open. No gap between the head of an open group and its first track.
6. **The program never opens, folds or resizes anything by itself**, with one exception: the large picture (3.11)
   folds all groups and puts them back.

### 5.4 The hard cases, by these rules

Heights in pixels, normal set first and small set in brackets. The timeline rests at 372 (292), has a second
resting height of 420 (356), and can be dragged up to the height that leaves the picture 200 high (652 in a window
of 1680 x 1050).

| Case | Sum | Height | Result |
|---|---|---|---|
| Seven groups, all folded | ruler 26 + lanes 294 + 7 gaps of 6 | 362 (274) | Fits at rest. No scrolling |
| The same in the large picture, timeline 260 (228) | ruler + 7 lines of 22 + 7 gaps | 222 (190) | All groups are lines. Fits |
| Pictures open: 4 tracks with clips, 2 empty. Six groups folded | ruler 26 + 6 lines 132 + head 26 + tracks 96 and 3 x 26 + empty 8 + 11 gaps of 4 | 410 (354) | Fits the tall height. At rest it scrolls by 38 (62) |
| Two groups open: Pictures as above and Voice with 2 tracks | ruler 26 + 5 lines 110 + Pictures 208 + Voice 26, 46, 26 + 12 gaps of 4 | 490 (416) | Scrolls: by 118 at rest, by 70 at the tall height. Each head sticks (5.8). No group folds by itself |
| The nine tracks of Sound open | ruler 26 + 6 lines 132 + head 26 + 36 and 8 x 26 + 15 gaps of 4 | 488 (426) | Scrolls: by 116 at rest. Fits when the timeline is dragged to 488. With "Lower tracks" it needs 478 (422). Each track shows its name, its level line and its wave |
| A scene with 119 tracks | 5.5 | | The group opens with the tracks used in the scene only |

### 5.5 Many tracks

Three rules keep a film with very many tracks readable.

1. **A title is one clip.** A title that has several layers (lines of text, shapes, a band, a picture) is one clip
   on one track of Titles. Its layers are seen and changed in Movement (6.5). The clip shows the count of its
   layers in mono `faint` at its right end when it has more than one. Tracks that held only the layers of titles
   are gone.
2. **Groups.** Seven lines hold any number of tracks.
3. **Tracks used here.** A group with more than twelve tracks opens with only the tracks that have a clip in the
   scene under the playhead (in a film without scenes: in the stretch the timeline shows). Its last row says how
   many are left out ("107 more tracks") and opens them all. The set is worked out when the group is opened, or
   when "Show the tracks used here" is chosen in the menu of the timeline. It never changes by itself, so no track
   jumps while the film plays or scrolls.

With these rules a scene with 119 tracks shows, with one group open, only the tracks of that group that hold a
clip in the scene, and the other groups as six lines.

### 5.6 Clips

Every clip: radius `r-clip`, the tint and the 2 px edge of its kind (2.2), 1 px between neighbours.

| Kind | Large | As a row or in a line |
|---|---|---|
| Picture | Small pictures over its length, each showing the frame at its own time, with rounded upper corners. Under them the name line (`h-t-name`) on the tint: name left in `dim`, length right in mono `faint` when the clip is wider than 150 | The name line only |
| Title | One block. The text of the title in Geist 500 at `cliptitle` size, `text` | The same text at `label` size |
| Caption | One block with the words of the caption, `label`, `dim` | The same |
| Look | One block with the name of the look, `label`, `dim` | The same |
| Voice, Music, Sound | The wave in `w1`, `w2` or `w3`. In a lane of 34 or more the name stands above the wave (15 high, `label`, `dim`) | The wave only; the name is in the tip |

- A name that does not fit ends in an ellipsis. A clip narrower than 24 shows no name.
- A clip whose speed is changed shows the speed in mono `faint` after its name ("50 %").
- A clip that is switched off is drawn whole at 0.4.
- A clip whose file is missing shows the `peak` dot before its name, and `blk` in place of its pictures or wave.
- A transition is a block of `blk` with a 1 px `line2` edge across the cut, two thirds as high as the lane.
- A clip that an AI made or changed carries the mark of 2.4. A clip that an AI plans is an outline in `line2` with
  its name in `faint`.

### 5.7 The hand on the timeline

**Selection.** A selected clip has a 2 px `hand` outline (radius `r-sel`) with 1 px `edge` outside. A selected
picture clip drawn large shows a **grip** at each end: 9 wide, as high as its pictures, `hand` with a 1 px `faint`
line in the middle. On every other clip the outer 6 of each end are the place to grab; the pointer shows the
left-right arrow there. (Version 0.1.0 had 3.) The grips are the one exception to the least size of 24.

**The tool** in hand is chosen by its key (V, T, C, B, N, Y, U, R, H, Z) or from the menu. There is no row of tool
buttons. The tool is told by the sentence at the left of the bottom line and, where the system has a fitting
pointer, by the pointer.

**Moving.** The clip follows the pointer at 0.9 with `shadow-float`. The place where it will land is an outline in
`hand`. A snap shows a 1 px `hand` line through all lanes. A tip beside the pointer gives the change in time
("+1:04"). Every key that changes the drag while it runs is a hint in the bottom line, with Esc first.

**Trimming with two frames.** A drag on an end of a clip trims it.

- While the drag runs, and only then, the picture is replaced by two frames side by side (3.2, sum 7): at the left
  the last frame of the clip before the cut, at the right the first frame of the clip after it.
- Above each frame is its name line: the name of the clip, then "last frame" or "first frame" in `dim`, and at the
  right the change ("+18") and the timecode in mono. Under the name line is the source line: a line `h-source` high
  whose `text` part is the part of the source that is used, on `line2`, and beside it in `dim` how much of the
  source is left ("9 s of this clip left after it", "Starts 2 s into its clip").
- The time row does not move and shows the timecode of the cut.
- A tip beside the pointer shows the change ("+18 frames", "1 frame").
- The right side shows In, Out and Length of the trimmed clip changing.
- The sentence in the bottom line names the kind of trim ("Trim, the rest follows."). Its hints: Esc cancel, then
  every key that the timeline takes while the drag runs, each read from the key set. A key is a hint there only
  if it really acts during the drag (section 14).
- With an end selected and no drag, the nudge keys trim it: Alt Left and Alt Right by one frame, with Shift by
  the larger step set in Settings, Editing. The two frames show from the first such key until 800 ms after the
  last. Left and Right alone keep their one meaning, one frame of the playhead.
- When the drag ends the picture returns at once.

### 5.8 Scrolling and zoom

- **Sideways.** The strip is the scroll bar (3.9). Shift and the wheel, or two fingers sideways, move the time.
- **Zoom.** Ctrl and the wheel zoom about the pointer. `=` and `-` zoom about the playhead. Shift Z fits the whole
  film into the timeline. Shift F fits the selection.
- **Up and down.** The wheel scrolls the lanes when they are higher than the timeline, and does nothing when they
  fit. A bar of 4 at the right edge shows while they scroll (4.15).
- The ruler stays. The head line of an open group stays directly under the ruler while its tracks pass, until its
  last track has passed.
- When a group is opened, its head stays where it was and what is under it moves down. If the head is in the lower
  third of the timeline, the timeline scrolls so that the head and three of its tracks are seen.
- When the selection moves by a key to a lane that is out of sight, the timeline scrolls the least distance that
  shows it.
- While the film plays and "Follow the playhead" is on, the timeline turns the page when the playhead reaches its
  right edge.

### 5.9 The empty timeline

A film with nothing in it has a timeline of `h-timeline-empty` with three groups, each one open lane: Pictures,
Voice, Music. The head column names them. The lanes hold no words and no buttons; the one invitation of the screen
is in the left side (8.1). A lane is a target: while something is dragged over it, it shows a 2 px `hand` edge.
Other groups appear when the first clip of their kind arrives.

### 5.10 The menu of the timeline

A click on the corner, or a right click on empty timeline, opens: Open all groups, Fold all groups, Show the
tracks used here, Add a track (with the seven kinds), Taller tracks, Lower tracks, and the switches Snapping,
Linked selection, Follow the playhead, Pictures on clips, Sound on clips. Each row shows its key.

A right click on a track name opens: Rename, Mute or Hide, Solo, Lock, Move up, Move down, Remove the track. A
track that is muted, hidden, solo or locked shows the icon of that state (16, `text`) at the right end of its name;
under the pointer the icons of the other states show in `faint` and can be clicked.

A right click on a clip opens the commands for the clip, with "All settings" and the tools of 3.8 at the end.

## 6. The views

### 6.0 What all tools share

A **tool** works on what is selected. There are seven: All settings, Effects, Colour, Sound, Movement, Words,
Masks and tracking. Cameras, Export and the Library follow the same pattern.

- **What it replaces.** A tool takes the place of the timeline and nothing else. It has the height the timeline
  had, so the picture does not move. The top bar, the picture with its time row, the strip and the bottom line
  stay. The first row of the tool is its head (4.10).
- **The left side** shows the list that goes with the tool. It changes to that list when the tool opens and back
  when it closes, unless the person chose another list meanwhile.
- **The right side** shows the tool's settings for the selection, then "All settings" and the tools, as in 3.8.
- **The time row** gets at most two switches from the tool, before "Fit".
- **The strip** stays and its box shows the stretch the tool works on.
- **The way out** is the same everywhere: "Back to the timeline" at the right end of the head, key F5. The key of
  the open tool also closes it. The key of another tool goes there directly. Esc does not leave a tool.
- **The picture goes to the clip.** When one clip is selected and the playhead stands elsewhere, a tool that works on
  a clip takes the playhead there as it opens: Movement and Masks to its beginning, Effects, Colour and All settings to
  its middle. When nothing is selected, Movement, Masks and Effects select the picture at the playhead. Opened with
  its key, the tool takes the keys: Tab goes to its first control.
- **The selection** stays alive. A click on another clip in the strip or in the picture moves the tool to that
  clip. Up and Down go to the cut before and the next cut, as on the timeline, and the tool follows.
- **Undo** works as on the timeline. Every change in a tool is one step.
- **One search field at most** besides "Do or find anything". Ctrl F goes to the search of the tool if it has one,
  otherwise to the search of the left side.
- **In a small window** lists and columns scroll, and what is cut ends with a row that counts the rest. The main
  button, a row that warns, and the way out never scroll away.
- An opened tool is remembered for the film, with the clip it was opened on.

| Tool | Key | Left side shows | Switch in the time row | Main button |
|---|---|---|---|---|
| All settings | F4 | stays as it was | none | none |
| Effects | Shift F4 | Effects | "Before" (Shift D) | none |
| Colour | F6 | Looks | "Before" (Shift D) and "Split" (Shift W) | none |
| Sound | F7 | Sound | none | none |
| Movement | F8 | Effects, at its part Moves | "Path" and "Safe area" | none |
| Words | F3 | Captions | "Captions" | none |
| Masks and tracking | F11 | stays as it was | "Show only the mask" | "Track on" |
| Cameras | Shift C | Footage | none | none |
| Export | F9, Ctrl E | stays as it was | "As it will be written" | "Export now" |
| Library | Ctrl 8 | closed | none | "Add at the playhead" |

"Before" shows the clip without what the open tool does to it: without its colour in Colour, without its effects
in Effects. It is one command with one key in both.

### 6.1 All settings (F4)

Every setting of the selected thing, as columns of rows in the place of the timeline. Picture 24, its first two
columns.

- Head: "All settings", the name of the thing, and at the right "Paste settings" with its key (Ctrl Alt V).
- One column for each part, each a `section` title and rows of `h-row`: **Clip** (In, Out, Length, Speed, Backwards,
  New frames, Shown), **Picture** (Position, Size, Rotation, Opacity, Fills the frame, Mixes as, Crop, Round
  corners, Depth, Parent, Matte), **Sound** (Level, Pan, Fade in, Fade out, Pitch), **Text** for a title (Text,
  Font, Size, Space between letters, Lines, Colour, Edge, Band behind), **Caption** for a caption (the rows of 6.6),
  **Effects** (the names of the clip's effects in order, each with a switch, and a row "Open Effects" with its
  key).
- The parts stand apart by space, 36 from the end of one to the text of the next. Only the first column, which stays,
  has a line beside it.
- A column is 240 wide. Columns that do not fit are reached by scrolling sideways; the head column of names stays.
- For a track the columns are Track (Name, Kind, Muted, Hidden, Locked, Follows cuts) and Sound (Level, Pan, the
  effects of the track). With nothing selected they are the settings of the film (Format, Frames, Colour,
  Loudness, Background).
- "Paste settings" opens a popover with the parts that can be pasted from the clip that was copied (Colour,
  Sound, Movement, Effects, Masks, Speed), each with a checkbox, and "Paste" as its main button. In a tool only the
  part of that tool is ticked at first.
- Left side: stays. Right side: the short rows of 3.8, with the row "All settings" drawn as open.
- Leave: F5, F4 again, or the row "All settings".

### 6.2 Effects and the graph (Shift F4)

The effects of the selected clip, in the order they work. Picture 24 from its third column on, and picture 25.

- Head: "Effects", the name of the clip, the sentence "Effects work from left to right." in `dim`, and at the
  right "Paste settings".
- **The row.** One column for each effect, 240 wide: its name with a switch, then its settings as rows. A drag on a
  name changes the order. Del on a chosen effect removes it. The last column holds "Add an effect" (it puts the
  focus in the search of the Effects list at the left), "Often used here" (five names), "Save these as a preset" and
  "Turn the row into a graph".
- **The graph** is shown in place of the row when the clip has branches. Each step is a box with a small picture of
  its result, joined by lines from left to right. Head: the same sentence. "Show it as a row" turns it back when the
  graph has no branch. The time row gets a second choice here, "Picture shows: The end, This step", a segmented
  control in place of the switch.
- Left side: Effects. A drag from it into the row adds an effect at that place; Enter adds it at the end.
- Right side: the settings of the chosen effect, then the end of 3.8 with the row "Effects" drawn as open.
- Leave: F5, Shift F4 again.

### 6.3 Colour (F6)

Picture 17.

- Head: "Colour", the name of the clip, the parts as words: Wheels, Curves, By hue, One colour, Detail, Match. At
  the right "Paste settings".
- Under the head, a row of the clips before and after this one as small pictures, the present one outlined in
  `hand`. A click moves the tool to that clip. Shift and a click add a clip, outlined thinner; the settings then go to
  all of them.
- **Wheels**: at the left the rows Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Warmth, Tint,
  Saturation. Then four wheels named Dark, Middle, Bright and All, each with its three numbers. Then one curve. The
  rows named Highlights and Shadows change how bright those parts are; the wheels tint them. The two never share a
  name.
- Curves, By hue, One colour (the key for a green screen is here), Detail, Match: each fills the same place.
- The picture shows the split when "Split" is on: Before at the left of a line that can be dragged, Now at the
  right, each named by a label on `scrim`.
- Left side: Looks. "on this clip" marks the look in use. Enter or a drag puts a look on the clip.
- Right side: one scope with a `select` for its kind (Red, green, blue; Brightness; Colour wheel; Histogram), and
  under it Brightest, Darkest, Mean, Clipped (black bars around the picture do not count), each in mono, and "Limit when exporting". Then the end of 3.8.
- Leave: F5, F6 again.

### 6.4 Sound (F7)

Pictures 18 and 19.

- Head: "Sound", what it works on ("6 tracks in 3 groups"), and at the right the facts of the whole film in mono:
  loudness in LUFS, range in LU, true peak in dB.
- Under the head, as high as 40: the loudness of the whole film as a curve with a `line2` line at the target. The
  stretches above the target are `peak` (2.4).
- One row for each sound track, in its group: name, a fader with its number in dB, M and S, a meter, and the names
  of the track's effects. A click on an effect name opens Effects on that track. On each clip a line shows its
  level; a drag moves it, Ctrl and a click add a keyframe.
- At the right of the rows, the meter of the whole film with a scale in dB. Labels of the scale that would touch
  are left out; 0 and the target always stay.
- Left side: Sound (Music in this film, Sounds, Record a voice, Read text aloud, Make music). The list scrolls; no
  part of it is dropped in a small window.
- Right side, for the selected clip or track: Level, Fade in, Fade out, Clean speech (Amount, Warmth), Duck music
  under it (By, Comes back in). These scroll where they do not fit. Under them, always in sight, for the film
  Loudness target and "Reach the target", a `Soft` button. The rest is in All settings. Then the end of 3.8.
- "Record a voice" has the key Ctrl Shift R in every place it is named.
- Leave: F5, F7 again.

### 6.5 Movement (F8)

Pictures 20 and 21.

- Head: "Movement", the name of the clip, a segmented control "Rows, Curves", and at the right the hint "Add a
  keyframe: Ctrl and a click" in `dim`.
- At the left of the tool, the layers of the clip as a list that folds: for a title its lines, shapes and bands
  (5.5); for a picture clip the clip itself. Under each layer its animated settings (Position, Size, Rotation,
  Opacity, Space between letters). The list scrolls, and a cut list ends with "3 more".
- **Rows**: one row of keyframes for each setting, on the time of the clip. **Curves**: the curves of the chosen
  settings. Each curve is drawn to its own range, from its lowest to its highest keyframe with a tenth of air. The scale
  at the left shows the numbers of the chosen curve only, with its name and unit above it. Curves that are not
  chosen are 1 px `faint`.
- The ruler of the tool follows 5.1: labels start 8 right of their tick, and short ticks stay out of the band of
  the labels. A label that the playhead at rest would cover is left out.
- When keyframes at two or more times are chosen, a bar in the ruler reaches from the first to the last, with a grip at
  each end. A drag on a grip stretches them, and the other end stays. By keys the row "First to last" at the right does
  the same. No keyframe leaves its clip or comes to lie on another.
- The picture shows the path of the chosen layer with its keyframes when "Path" is on, and the safe area when "Safe
  area" is on. A drag on a keyframe in the picture moves it; a tip shows "Keyframe 2  1010, 330".
- Left side: Effects, at its part Moves.
- Right side: for a title Text and Font; then the chosen keyframe ("Keyframe 2 of 3"): Position, First to last (when several are chosen), Arrives, Leaves; then Blur
  of movement, Follows the sound, Formula. Then the end of 3.8.
- Keys: `[` and `]` go to the keyframe before and the next keyframe, Shift K adds or removes a keyframe, Shift G switches Rows and
  Curves.
- Leave: F5, F8 again.

### 6.6 Words (F3)

The words spoken in the film and its captions. Picture 22.

- Head: "Words", what it holds ("37 lines, said in 1:55"), a segmented control "Cut the film, Correct the text", a
  search field ("Search the words") with the count of hits, the language, and the way out.
- The lines stand in columns that are read downward, each with its time in mono `faint`, under the head of its
  scene. The word at the playhead is `text` 500 on `raise`. Where more columns follow, the beginning of the next one
  shows and fades out at the right edge. The name of a scene is `text` 500, with more air above it than between lines.
- **Cut the film**: selecting words and pressing Shift Del cuts them from the film and closes the gap; Del cuts and
  leaves the gap; Enter starts a new caption at the caret. **Correct the text**: the words are a text field, and
  the film is not cut.
- The count of hits reads "3 of 9": nine hits in the film, and the third in the order of time is the one at or
  before the playhead. Enter goes to the next hit, Shift Enter to the one before.
- Left side: Captions, the styles (Plain, On a band, Word by word, Large, few words, With an edge). It holds six
  things, so it has no search field (3.6). The tool's search is then the only one beside the field.
- Right side: Font, Size, Place (Low, Middle or High, and the distance from that edge in %), Width, Lines at most,
  Letters in a line, Words light up as spoken, Band behind, Edge, In the export, Another language. At most eight
  rows show; the rest is in All settings. Then the end of 3.8.
- The switch "Captions" in the time row shows or hides the captions on the picture.
- Words is also opened by the row "Open Words" at the head of the Captions list, and by the row "Words" in the
  right side of a caption.
- Leave: F5, F3 again.

### 6.7 Masks and tracking (F11)

Picture 23.

- Head: "Masks and tracking", the name of the clip, "Add" and the shapes as words: Rectangle, Ellipse, Drawn shape,
  Subject, Face, From another clip.
- The clip as a row of small pictures on its own time. Under it one row for each mask: a switch, its name, and the
  stretch over which it is tracked. Under that, "How sure the track is" as a curve from 0 to 100 %, with a `line2`
  line at 60 %. A stretch under the line is drawn dashed in `text` and named "Look here"; it is not red (2.4). Before anything
  is tracked one sentence stands there instead of the curve, and without a mask the row is left out.
- The picture shows the mask with its handles. "Show only the mask" in the time row shows it white on black.
- Right side: Shape, Works on, Side, Soft edge, Grow, Strength, Follows, "Tracked 89 of 116 frames", Steady the
  shot, then "Track on" (the main button of the tool) and "Track back". Then the end of 3.8.
- Leave: F5, F11 again.

### 6.8 Cameras (Shift C)

For a clip made of several cameras. Picture 26.

- Head: "Cameras", the name of the clip, the sentence "Press a number while it plays. The cut lands on the frame
  you see.", and at the right "Open as a flat clip".
- The cameras as numbered pictures in the place of the timeline, all playing in step. Under them a row "Cuts" (the
  parts, each with the number of its camera) and a row "Sound".
- Keys: 1 to 9 cut to that camera at the playhead while it plays or stands. Alt 1 to Alt 9 change the camera of the
  part under the playhead. The digits act only while no field holds the caret (3.13).
- Right side: A key cuts (At once, On the next beat), Sound from, In step by, the offset of each camera in frames
  ("-1 frame", "+3 frames"), Same colour on all, Cuts so far, "Put in step again". Then the end of 3.8.
- Cameras is opened by Shift C and by the row "Cameras" in the right side of such a clip. The key is listed in
  Settings, Keys.
- Leave: F5, Shift C again.

### 6.9 Export and its queue (F9, Ctrl E)

Pictures 27 and 28.

- Head: "Export", what will be written ("the whole film, 5:02"), and the way out, "Back to the timeline", as in
  every tool.
- Four columns.
  1. **Format**: Web, 1920 wide; Web, 3840 wide; Phone, upright; Master; Sound only; Short loop; For another
     editor. The last row, "All formats and your own", is fixed to the lower end of the column and never scrolls
     away. A format is named by its use and its width, never by a height the film may not have.
  2. **File**: Name, Place, Part (Film, Marked, Scenes), Size ("1920 × 804"), Quality, Captions,
     Loudness, then one line in `dim` ("About 148 MB, 2 minutes 40 s to write"), then "More" (frames a second,
     colour, sound and file details).
  3. **Checked before writing**: Loudness, Black frames, Missing files, Captions, each with what was found and
     "Show", which marks the places on the strip. Under them, fixed to the lower end: the line that counts what
     needs a look ("1 thing to look at first"), with "3 of 41 parts are new" before it when parts of an earlier
     export are kept, then "Export now" (the main button, Enter) and "Add to the queue"
     (Shift Enter). The line that counts is part of the block of the buttons and is never cut.
  4. **Queue**: each export with its progress, "Pause", then "Waits" or "Done", and "Show in folder". A line that
     is done reads its size and the time it was written ("51 MB, written at 14:02"). One that failed has the
     `peak` dot and says why. Films that were only added wait here, also after a restart, until "Start the queue".
     One that was cut off when the program closed reads "Not finished" with "Go on" and "Take out", and nothing goes
     on by itself.
- While Export is open, Export in the top bar is drawn as open (`raise` with `text`), not as off.
- The switch "As it will be written" in the time row shows the picture at the size and colour of the format.
- Right side: the facts of the film (Length, Picture, Frames, Colour, Tracks, Scenes), then the end of 3.8.
- Leave: F5, F9 again. An export that runs goes on; its progress is the state in the top bar.

### 6.10 The library (Ctrl 8)

Everything that can be put in a film and is not the film's own footage: music, sounds, titles, templates, and recipes. It is
the large form of the lists Titles and Sound. Picture 30.

- It is opened by Ctrl 8, by the row "The whole library" at the end of the lists Titles and Sound, and by name in
  the field.
- Head: "Library", one search field ("Search the library"), the words All, Music, Sounds, Titles, Templates, Recipes, and
  the switches Favourites and Mine.
- The left side is closed while the library is open, because it would show the same things twice. It returns when
  the library is left. So the screen has one search field beside "Do or find anything".
- Things stand in columns by kind, as cards. A title's card shows the title itself: its own sample words in its
  own font and colours, on the frame at the playhead dimmed by half, so that no two cards look alike. A name takes
  up to two lines.
- Space plays the chosen thing in the picture; the label says "Trying:" and its name. Enter, or the main button
  "Add at the playhead" in the right side, puts it in the film. A drag puts it at a place.
- Right side: the facts of the chosen thing (length, key, speed, who made it, licence) and the main button.
- A recipe makes a whole film. Enter, or its main button "Make a film", opens the sheet of the recipe: footage, its
  fields, words or rows, shape and length. The main button of the sheet is off with a reason while something is missing.
  Kinds of film that are kept back are not shown.
- Leave: F5, Ctrl 8 again.

### 6.11 The whole film (Shift S)

The film by chapters and scenes. Picture 10. It exists when the film has scenes, or scene cards.

- **What it replaces.** Everything between the top bar and the bottom line. The picture moves into a column at the
  right (`w-column` wide) with its time row under it.
- At the left, the chapters as rows: the name of the chapter, its start in `dim` and its length in `faint`
  ("3:58 long") in a column of `w-chapter`,
  then its scenes side by side, all to one scale of time. A scene is a small picture with, under it
  (`h-scene-foot`), its number and name, its length in mono, and its sound as a wave. Marks on a scene: a tick for
  each note, and the mark of 2.4 where an AI changed it.
- Left and Right choose a scene, Up and Down a chapter, Space plays from the chosen scene, **Enter opens it**: the
  view closes and the timeline shows that scene from its first to its last frame.
- The column at the right shows the chosen scene: number and name (`title`), length, its note, the rows Clips,
  Voice, Music, Look, Notes, its clips as list rows, then "Open scene" (the main button, Enter) and "Hand this
  scene to Claude" (it opens the sheet of 7.2 with "This scene" chosen).
- **Planned scenes**, which have a card and are not in the film yet, stand under the map as outlines in `line2`, by
  chapter: number, name, length, and two lines of what the scene is for. They are to the scale of the map, and never
  narrower than 132. The arrows go on from the last scene to them. Enter opens "What it is for", F2 the name.
  "Lay it into the film" puts its shots, its words and an empty card for each picture that is missing on the timeline,
  after the scene before it. It is one undo step.
- **The scene card** is in the column at the right: what the scene is for, its words, its shots, and who wrote it last.
  A planned scene shows its card alone. A scene in the film with a card has two faces, "Card" and "In the film" (the
  rows and clips from above), and one without has "Add a scene card". Each text is typed where it stands: Enter keeps it,
  Tab keeps it and goes on, Esc brings back the old text. Words said in the footage can be removed but not changed.
  Esc on a control of the column gives the arrows back to the map.
- **The treatment** is a sheet (4.9), opened with "Treatment" above the scene, or T: what you asked for, what the film
  says, for whom, how long, style, how it runs, what is still open, and what it is made from. "Keep" is one undo step and
  writes only the fields that were changed.
- F2 renames the chosen scene. A drag on the border between two scenes moves it. The commands "New scene from In
  to Out", "Cut the scene here", "Join with the next scene" and "New chapter here" are in the menu and the field.
- A film without scenes and without cards has no whole-film view. Shift S then says so in the bottom line ("This film has no scenes
  yet.") and the field offers "New scene from In to Out".
- Leave: Shift S again, F5, or Enter on a scene. Shift Z keeps its one meaning: it fits the whole film into the
  timeline, and does nothing here.

### 6.12 Settings (Ctrl ,)

Picture 29.

- **What it replaces.** Everything under the top bar. The bottom line stays.
- At the left a list of the parts: Connections, Control, Keys, Look and size, Editing, Sound output, Storage,
  About. Up and Down move in it.
- At the right **one part at a time**, in one column at most 640 wide, read from top to bottom. Sections have a
  `title` and 32 above them; rows are `h-row`. Nothing stands beside the column.
- Head of the page: "Settings" and the way out. It reads "Back to the timeline" when a film is open and "Back to
  the start page" otherwise, key F5 in both; Ctrl , also closes it.

**Connections.** Agents on this computer: a switch "Let them connect", the address and the key to copy, and one row
for each known agent (Claude Code, Codex, Cursor, VS Code) with "Set up". An agent that is connected shows a check
of 16 in `text` and the word "Connected" in `dim`. It never shows a white square. The built-in AI: Service
(Anthropic, OpenAI, a program on this computer), Address, Key, Model, "Try it". Servers the AI may use: one row each, "Add a
server", "Sign in". Services with keys stand in the same list.

**Control.** Three things, in this order.

1. **It gets**: The whole film, This scene, These tracks, This range. This is what the sheet of 7.2 offers first.
2. **It asks**: At every stage, At the start and the end, Never.
3. **Outside the film**: a table with one row for each thing an AI can do outside the film and three columns,
   **Allowed, Ask me, Never**, one chosen in each row. The rows: Read files of the film, Read other files, Write
   files, Delete or overwrite files, Use the network, Send data to other services, Spend money or credits, Start
   other programs. Under the table "Budget" and "Rules for one agent" and the folders an AI may use.

Above the table stands one line: "What is set here for things outside the film always wins over the two settings
above." "It asks" is about the film: how often an AI stops to show its work. "Ask me" in the table is about one act
outside the film. They are different words on purpose.

**Keys.** The key set (V-O-U-Y, Final Cut Pro, Premiere Pro, DaVinci Resolve), a search field ("Search keys"), and
every command with its key. A click on a key and a press of the new one changes it; a key that is taken says by
which command before it is changed. Every command of section 10 is here, Cameras with Shift C.

**Look and size.** Colours (Dark, Light, As the system), Size (Compact, By the window, Roomy), Clips (Quiet tint,
Thin edge only, Full colour) with the seven kinds as samples, Pictures on clips, Sound on clips, Keys beside
commands, Less motion.

**Editing.** Snapping, how far a key nudges, lengths of new stills and transitions, Follow the playhead, Linked
selection. **Sound output.** The device and its level; with nothing playing its meter shows nothing, as in 3.10.
**Storage.** Light copies, kept parts of exports (with "Clear", off while an export is unfinished), unsaved films and what they take. **About.**

## 7. The AI in the window

Two settings say what an AI gets and how often it stops to ask. They are separate and they have the same wording in every place.

- **It gets**: The whole film, This scene, These tracks, This range.
- **It asks**: At every stage, At the start and the end, Never.

What an AI may do outside the film (files, network, spending, other programs) is a third, separate table in
Settings, Control, with the columns Allowed, Ask me, Never (6.12). That table always wins over the two settings.

One verb is used for an AI at work, in every place: it **edits** ("Claude edits scene 33"). **Holds** is used only
for the part it was given ("Holds: Scene 33"). An AI never "builds", "works on" or "has" a part.

The person is never locked out. Everything in the film can be selected and changed by hand at any time, also
inside the part an AI holds (7.7).

In stage 1 everything in this section is drawn from one value with made-up data (`AiView`, in
`crates/vv-desk-base/src/ai_state.rs`). Stage 2 fills that value from the real state and changes no view.

### 7.1 The control switch

In the centre of the top bar. `h-switch` high, radius `r-field`, 1 px inner edge `line2`, two halves, label `body`
500.

| State | Left half | Right half |
|---|---|---|
| The person edits, nothing is handed over | "You edit", filled `solid` with `onsolid` | "Hand to Claude", `dim` |
| An AI has a part and its plan is not agreed to yet | "Take back", `dim` | "Claude plans scene 33", filled `aibg` with `onai` |
| An AI edits | "Take back", `dim` | "Claude edits scene 33", filled `aibg` with `onai` (in light with a 1 px `aiedge`) |
| The AI is paused | "Take back", `dim` | "Claude is paused", `ai` text with a 1 px `ai` edge, no fill |
| The AI waits for an answer | "Take back", `dim` | "Claude asks", filled `aibg` with `onai` |
| The AI has finished | "You edit", filled `solid` | "Claude is done. Look", `ai` text. A click opens Since (7.8) |

- The filled half says who edits now. The words of the right half follow what it holds: "Claude edits the whole
  film", "Claude edits scene 33", "Claude edits Music 2", "Claude edits 2 tracks", "Claude edits 12:35 to 12:42".
- A click on "Hand to Claude", or Shift H, opens the sheet of 7.2. A click on "Take back", or Shift H while an AI
  edits, takes the part back (7.7). A click on the right half while an AI edits shows its steps in the right side.
- The half that can be pressed to change who edits shows its key after its words, in `faint`: "Hand to Claude
  Shift H", "Take back  Shift H". The filled half shows no key.
- The name is that of the AI: for the built-in one the family of the connected model ("Claude", "GPT", "Gemini"; "the
  AI" while none is connected), the agent's own name for one that connects from outside ("Codex edits scene 12").
- "Claude is done. Look" names the AI whose changes Since opens with. When those were looked at, the half reads "Hand
  to Claude" again, also when an older job still has changes that wait.
- While no model is connected the right half reads "Hand to the AI" and a click opens Settings, Connections.
- An agent that proves no name has the mark "not proven" beside its name, here, in the sheet and in the steps.
- The start page has no switch.

### 7.2 The hand-over sheet

A sheet (4.9) that hangs under the switch, `w-pop` wide. Picture 11.

1. Title: "Hand to Claude".
2. **It gets**: a segmented control with the four choices. The sheet offers what the selection allows. A choice
   that it does not allow is drawn off with a tip that says why ("The film has no scenes", "Select a clip or a
   track first", "Mark In and Out first"). Under the control one line in `dim` says what the chosen one means now:
   "24:06, 30 tracks", "Scene 21, Osprey, 0:36", "2 tracks: Main, Second camera", "00:12:35:12 to 00:12:42:09". At
   first the choice from Settings, Control is chosen; if the selection does not allow it, the smallest one that it
   allows, in the order This range, These tracks, This scene, The whole film.
3. **It asks**: a segmented control with the three choices. At first the choice from Settings, Control.
4. A field of `h-area`, placeholder "What should it do?". The sheet opens with the caret here.
5. One line in `dim`: "Edit there at any time and it is yours again."
6. Buttons: "Hand over" (`Primary`, Enter) and "Cancel" (`Soft`, Esc).

**A whole film in stages.** While the built-in AI gets the whole film, a switch stands above the buttons: "In stages,
with a treatment first". It is on for a film without clips and off for a film that is cut already. While it is on, the
sheet shows in this order what the film will need as an estimate, from the length in the treatment, or for a film of a
minute while no length was said, which the line says; "Stop at" with three fields for hours, requests and tokens (or
money, when the connection has a limit in money); and what is sent where. The tokens start at twice the least of the
estimate. A limit that the person chose for the connection stays as it is, and when it lies below the estimate a line
says that the work will stop and ask before the film is done. The film has to have a file, because its
papers and the place where the work stands are kept in it: "Hand over" asks for a name first when it has none. The same
sheet with the title "Go on with the film" goes on with a film that was begun; it says where that stands and shows "Stop
at" again.

Keys. Enter hands over. Shift Enter starts a new line. Tab goes to the next control. Left and Right change a
segmented control that has the focus. Esc cancels. Shift H does not close the sheet while the caret is in the field,
because there it types an H; the hints say so by not showing it:

- caret in the field: "Handing over scene 21.  Enter hand over  Shift Enter new line  Tab to the settings  Esc
  cancel"
- focus on a segmented control: "Handing over scene 21.  Left Right choose  Enter hand over  Esc cancel"

When an agent from outside asks for a part, the same sheet opens with the title "Codex asks for scene 12" and the
buttons "Give it" and "Not now". What it wrote as its reason stands in the place of the field. The part it named takes
the place of its kind among the four choices ("Scene 12" for "This scene"). What it asks for outside the film (folders
to read, folders to write, paid requests, sending) stands under "Outside the film, for this job", one row each with a
switch. Money is off at first; every row can be refused by itself.

**A request in the field is a hand-over too.** The field of the bottom line has a chip "To Claude: scene 21". Enter
hands over that part for this request alone, without the sheet. The part is the choice from Settings, Control; when the
selection does not allow it, the scene at the playhead, or the whole film where there are no scenes. In a film of 8
scenes or more "The whole film" begins with the scene at the playhead, and a second row offers the whole film. What another AI
holds is left out. A click on the chip changes it. When the work is done the part is the person's again.

### 7.3 The part an AI holds

Shown by a thin line and small marks, never by a filled field. Picture 12.

- **On the timeline**: a 2 px line in `aibg` directly under the ruler from the first to the last frame of the part,
  and a corner mark of 11 at each of its four corners (the lower ones under the last lane). At the left end, above
  the line, the tab: the name and the part ("Claude, scene 33"), `h-tab` high.
- **Tracks**: when it holds tracks, the line runs over the whole width and a 2 px line stands at the left of the
  name of each held track. The tab says "Claude, 2 tracks", or "Claude, Music 2" when it is one.
- **The whole film**: the line runs over the whole width and the tab says "Claude, the whole film".
- **On the strip**: a 2 px line on the upper edge of the held stretch.
- **In the whole-film view**: the same line over the held scenes.
- In light every line and mark has its 1 px `aiedge` (2.3). While the AI is paused they are `aiweak` and the tab is
  `pop` with `ai` text.
- Clips inside the part look as always. They are not dimmed and not locked.
- Tabs never overlap: that of the shorter part shows only the name, or nothing where the name has no room either. A tab
  under the head of the playhead moves beside it.

### 7.4 The right side while an AI edits

The right side has two faces, and the person's hand chooses.

- **With something selected** it shows the settings of the selection as always. Above the head stands one row
  (`h-row`): a square of 8 in `aibg`, then "Claude edits scene 33, step 5 of 9" in `dim` and a chevron. A click on
  it shows the steps.
- **With nothing selected**, or after that click, it shows the steps. Above the head stands one row with the name
  of the selection and "your selection" in `faint`, if there is a selection; a click returns to its settings.

The steps face, from the top:

1. "Claude edits scene 33" (`title`), the pin.
2. The request the person wrote, in `dim`, at most two lines; its tip shows it whole.
3. Two rows: "Holds" with the part ("Scene 33"), "Asks" with the choice ("At the start and the end"). A click on
   "Asks" changes it in place.
4. The steps, one row each: a done step has a check of 16 in `dim` and its name in `dim`; the step it is at has the
   square of 8 in `aibg`, its name in `text` and its share in mono ("5 of 9"); a step to come has a hollow square
   in `faint` and its name in `faint`.
5. For the built-in AI the talk: what it said, what it did (steps in `dim`, folded to "3 steps" when there are many)
   and the pictures it looked at, newest at the bottom. It follows the newest line until the person scrolls away. The
   whole list from 1 to 5 scrolls; the step it is at stays at the edge it went out of. While a plan waits for the yes the
   list stands at its top, so that the whole plan is in sight.
6. When the AI asks: its question as text in `ai`, and under it the answers as `Soft` buttons. The same place holds the
   start ("Claude plans 5 stages. Start?" with "Start" and "Not yet"), the stop after a stage ("Go on", "Stop here") and
   a limit that was reached ("Go on with 890,000 tokens?"). The first two answers show their keys, Alt Enter and Alt
   Shift Enter; so does the right half of the switch while something asks. After a fault it holds the one next step.
7. One quiet line: what it used ("83,160 of 400,000 tokens"), and "Open the talk". That shows the whole talk as a sheet
   over the picture, never over the timeline. Esc closes it.
8. Directly above the end of the side (3.8), which stays: "Pause" (it reads "Resume" while paused) and "Take
   back", two `Soft` buttons side by side, each with its key after its label in `faint` (P, Shift H). While the steps
   show, the end of the side keeps only "All settings" when the other rows would take more than a quarter of the side.

**While it makes a film in stages** the steps are its six stages, and under them stands "Scenes" with how many are cut:
one row for each scene card with its number, its name and one word (planned, laid, now, cut, checked, done). They fold as
the steps do. A click goes to the scene in the timeline, or to the whole film where the scene is only planned. The step
"Edit" says which scene it is at ("Edit, scene 3 of 6"). The quiet line counts tokens against "Stop at"; its tip has the
requests, the cost and the hours.

**The treatment** is a question with three answers: "Start" (Alt Enter), "Send back" (Alt Shift Enter) and "Read it".
"Read it" opens the treatment, where it can be changed. "Send back" asks what should be different and gives these words to
the AI, which writes the treatment again and asks once more. Words in the field at the bottom do the same; they are never
a yes. A yes belongs to the treatment that was asked about: when that changed meanwhile, the yes does not count and the
question stands again, with "Go on" in the place of "Start" and what changed. Nothing is cut before the yes.

**Going on after a restart.** Nothing starts by itself. When the film opens and the work on it was cut off, a message
says where it stood ("Claude was at scene 3 of 6 of this film") with the act "Go on". The same words stay above the
steps with "Go on with the film", which opens the sheet of 7.2.

When the steps do not fit: the step it is at always shows. Done steps become one row ("3 done"), then steps to
come become one row ("4 next"). A click on such a row opens it and the list scrolls. No step leaves without a
row that counts it.

When the person looks at the whole film, its own column stands at the right. A click on the switch leads back to the
steps. If the AI stops by a fault meanwhile, a message says so with the act "Show why".

### 7.5 What the AI does, on the timeline and the picture

- **Its place in time**: a 2 px line in `aibg` through the lanes with a tab ("Claude, now"). When the person's
  playhead is in the same view, the person's playhead carries a tab "You" (`hand` with `stage` text).
- **The clip it edits now**: a 2 px outline (2.4).
- **Clips it made or changed**: the mark of 7 in `aibg`, always 5 in from the top left corner of the clip, on
  every kind of clip.
- **Clips it plans**: outlines in `line2` with the name in `faint`. Not yellow.
- **The small picture**: the frame the AI edits, `w-inset` wide, in the lower right corner of the picture,
  radius `r-sel`, `shadow-float`, with a label line (`h-note`) on `black`: "Claude, now:" and the name of the clip.
  A click on it moves the person's playhead there. It has a close button; closed, it stays closed until the next
  hand-over. It shows only while the AI's place is not the frame the person sees.
- At most these yellow things are on the screen at once: the half of the switch, one tab and one line for each
  part, the line of its place with its tab, the marks on clips, one outline, and one square in the right side.

### 7.6 Notes

A note is a line of words pinned to a frame, for the AI or for oneself.

- `/` starts a note at the playhead: the field in the bottom line gets a chip "Note at" with the timecode and the
  caret. Enter pins it. Esc leaves without a note.
- On the timeline a note is a tab at its frame, `h-note` high, above the lanes: the person's words on `hand` with
  `stage` text ("You: hold this one longer"). The AI's answer follows it on `pop` in `ai` text ("Done, +20
  frames"). No part of a note is filled yellow.
- All notes and markers are in the list Notes of the left side (Ctrl 7), in the order of time. A click goes to the
  frame. A note the AI has answered shows the answer under it.
- A note inside a part an AI holds is read by that AI at its next step. A note anywhere else is the person's own.
- While a note is written the hints are those of a text field: "Writing a note to Claude at this frame.  Enter pin
  it  Esc leave". P is not shown, because there it types a P.

### 7.7 Pause, take back, and the hand that wins

- **Pause** (P, or the button): the AI stops after the change it is writing. Line and marks become `aiweak`, the
  switch reads "Claude is paused". P or "Resume" lets it go on.
- **Take back** (Shift H, the left half of the switch, or the button): the part is the person's again. The AI
  stops at once, and only a change it is writing is finished. The talk ends with "Stopped here." What it changed so far stays in the film and is listed in Since. Nothing is
  asked. A message says "Scene 33 is yours again. Claude stopped at step 5 of 9." with the act "Hand it back".
- **An edit by the person inside a held part** takes back what the hand touched, at once and without a question:
  the scene around the edit if the film has scenes, otherwise the clips touched and the time they cover. The AI
  keeps the rest of its part and goes on there. The line over the part is cut around what was taken back, and the
  same message appears.
- The sentence in the bottom line says so before it happens: "Claude edits scene 33. Edit there and it is yours
  again."
- **Undo** (Ctrl Z) undoes the person's own last change. It never undoes a change of an AI. Those are undone in
  Since.

### 7.8 Since, and play what changed

Since shows what an AI changed while the person was not looking. Picture 16.

- It opens when the person clicks "Claude is done. Look", and with Ctrl Shift H at any time.
- **What it replaces.** It is the whole-film view (6.11) with another right column. The map at the left marks the
  scenes that were changed. In a film without scenes the map is one row: the film to scale, with the changed
  stretches marked.
- The column, from the top: the picture with its time row; "Since 14:06" (`title`; the time of the hand-over, or
  of the last look); one sentence with true numbers ("Claude edited for 58 minutes. 143 changes in 11 scenes."); the
  main button **"Play what changed"** with the length of that play in mono ("0:56") and its key (Shift Space).
- **Play what changed** plays only the changed stretches, each with 2 s before and after it, one after the other.
  The label on the picture names each ("Changed: scene 33, Walkers"). Space stops. Up and Down go to the change
  before and the next one.
- **"Choices it was not sure about"** with their count: one row each, with the square of 8 in `aibg`. The open one
  shows two small pictures, "Before" and "Now", its reason in `dim`, and three `Soft` buttons: **Keep**, **Undo**,
  **Ask**.
- **"Measured after each change"**: one row for each kind of change with its count in mono ("Cuts moved onto
  words 41"). A click shows only those on the map.
- If the person edited scenes during that time: "It did not touch the scenes you edited: 7, 21 and 30."
- At the end "Undo all 143 changes", a `Soft` button. It is one step and can be redone.
- A scene is always named by its number and its name. Small pictures in the list all have the size of
  `h-list-thumb`. A name takes two lines before it is cut.

Keys, while the list has the focus: Up and Down go to the change before and the next one, and the picture shows it.
**Enter keeps** it. **Shift U undoes** it. **Shift Q asks** about it (the field opens with the change as a chip).
Backspace is not used here; it means delete and nothing else. A kept change shows a check in `dim`, an undone one
the word "Undone", an asked one "Asked".

Leave: Esc, Ctrl Shift H again, or F5. A new hand-over leaves it too. When no choice is open any more, the switch returns to "You edit" and "Hand to
Claude".

### 7.9 Questions about things outside the film

When an AI wants to do something outside the film that is set to "Ask me" (6.12), a sheet names the act and what
it touches ("Claude wants to write a file: Desktop/osprey-still.png"), with the buttons "Allow once" (`Primary`,
Enter), "Always allow" and "No" (Esc). It hangs under the switch. Nothing outside the film happens before an
answer. An act that is set to "Never" is not asked; the step says that it was not done. This sheet is shown
whatever "It asks" is set to.

### 7.10 More than one AI

Each AI has its own part, its own tab and its own line. All use the same yellow; the tab tells them apart by name.
The right half of the switch then reads "2 AIs edit" and a click opens a menu with one row for each (name, part,
state) and the acts Pause and Take back for that one. In the steps a chooser above the title names each with its state.
When one is done while another goes on, a message says "Codex is done with scene 33." with the act "Look". Shift H then opens the same menu. Two AIs never hold the same
part.

## 8. The first minute and the start page

### 8.1 The first minute: an empty film

The frame of section 3 with nothing in it. Picture 07.

- **Top bar**: the name "Untitled film" (F2 renames), no path, the switch as "You edit" and "Hand to Claude".
  Export is drawn off.
- **Left side**: Footage is open. It holds the **one invitation** of the screen: a place to drop (4.13) with "Drop
  footage here" and under it in `dim` "Video, pictures, sound, or a folder". Under the box three rows: "Add footage"
  (Ctrl I), "Add a folder" (Ctrl Shift I), "Record a voice" (Ctrl Shift R), each with its key at the right.
- **Picture**: a `black` box in the shape of the film. In its centre, in `display`, the format ("1920 × 1080, 24
  fps") and under it in `dim` "Your first clip can change this." Under those a segmented control for the shape:
  Wide, Tall, Square, Cinema. The box says nothing about adding footage. Once there is footage and still no clip, the
  main button "Put it in the film" ("Put all 5 in the film") stands under the shapes. Enter does it from anywhere.
- **Time row**: as always, at 00:00:00:00, the play buttons drawn off.
- **Right side**: "Untitled film", "Film settings", the rows Format, Frames, Colour, Loudness,
  then "All settings" and the tools, drawn off until there is a clip.
- **Strip**: empty. The time row above it says the length.
- **Timeline**: the empty timeline of 5.9, three empty lanes without words.
- **Bottom line**: the sentence "An empty film." and the hints for adding footage and for the field. The field is
  closed. The level display shows two empty bars.
- When the person opens the field in an empty film, its list shows three entries under "To begin": "Record a
  voice" (Ctrl Shift R), "Say what the film is about and hand it to Claude" (Shift H), "Open a finished film and
  look inside" (Ctrl O). It does not repeat "Add footage", and it names no script.

When the first clip arrives and its size or its frames a second differ from the film's, the film takes the format
of the clip and a message says so ("The film is now 3840 × 2160, 25 fps, like its first clip.") with the act
"Undo".

### 8.2 The start page

Shown when no film is open. Picture 08.

- **Top bar**: the mark and "V-O-U-Y VIDEO", the menu button, the window buttons. No switch, no undo, no Export.
- **The block**, `w-start` wide, centred from left to right and between the top bar and the bottom line. When the
  window is lower than the block, the page scrolls.
  1. "New film" in `display`.
  2. Two boxes side by side, each `h-start-box` high, `gap-start` apart.
     Left: a place to drop with "Drop footage here", in `dim` "Video, pictures, sound, or a folder", and the `Soft`
     button "Add footage" (Ctrl I).
     Right: the label "Or say what the film should be" above a field of the same height. The label is always
     there, also when the field holds text. Under the field, at the left, a `select` "Claude asks" with the three
     choices of "It asks", and at the right the main button of the page, "Start" (Enter). "Start" is drawn off
     until there is footage or text.
  3. If a film was not saved when the program closed: one line that names it and its time, with "Open it" and
     "Discard".
  4. "Recent" (`title`) and at the right of that line the `Soft` buttons "Open a film" (Ctrl O) and "New empty
     film" (Ctrl N). Under it the recent films as cards in four columns: a picture, the name, when it was last opened.
  5. "Kinds of film" (`title`): 8 recipes in four columns and "Show all". Each is its name and one sentence, without
     a surface or a sign, and the words begin at the edge of the column. Under the pointer a `raise` surface reaches
     8 out of the words. Each opens the sheet of its recipe (6.10).
  6. "Samples" (`title`): the sample films as cards.
- **Bottom line**: the sentence "No film is open." with the hints for a new film and for opening one, and the
  field. No level display.
- Files dropped anywhere on the page start a new film with them. A CSV or TSV file, dropped here, on the picture, on the
  lanes or on the footage, opens a sheet that asks which chart to make from it.
- Enter in the field starts. Shift Enter starts a new line. With a built-in AI that can work in stages, "Start" opens the
  hand-over sheet (7.2) for the whole film with the words in it and "In stages" on. Nothing is sent before "Hand over",
  and the words stay on the page until then. With another connection the words go to it as a request.

## 9. Words

One word for one thing. The left column is the word the window uses. The right column lists words that are not
used for it, in the window, the menus, the tips, the manual and the names of commands.

### 9.1 Things

| Word | Means | Not used |
|---|---|---|
| Film | The project and what it will become | Project, movie |
| Footage | The files of a film: video, pictures, sound | Media, assets, clips (for files) |
| Clip | One piece on the timeline | Shot, item, event |
| Scene | A named stretch of the film | Sequence, segment |
| Chapter | A named run of scenes | Act, section |
| Track | One lane of clips | Layer (on the timeline) |
| Group | The tracks of one kind: Captions, Titles, Looks, Pictures, Voice, Music, Sound | Folder, bus |
| Layer | One part inside a title, seen in Movement | Track (inside a title) |
| Title | Text or drawn shapes put on the picture, one clip | Text clip, graphic |
| Caption | The spoken words shown on the picture | Subtitle |
| Look | A set of colour settings with a name | Grade, LUT, preset (for colour) |
| Effect | Something that changes a clip and has a name | Filter, plug-in |
| Graph | The effects of a clip when they branch | Nodes, node tree |
| Marker | A named point or stretch on the film | Flag |
| Note | Words pinned to a frame, for an AI or for oneself | Comment, message |
| Keyframe | A value fixed at a frame | Key (that word is for the keyboard only), point |
| The picture | The large picture of the film | Monitor, viewer, preview, canvas |
| The time row | Time and play under the picture | Transport |
| The strip | The whole film to scale | Minimap, overview |
| The left side, the right side | The two sides of the picture | Panel, sidebar, inspector, browser |
| The field | "Do or find anything" | Palette, command bar, chat |
| The bottom line | Hints, the field, the level display | Status bar |
| The level display | Meter with its peak, bottom right | Volume |
| Monitor volume | How loud the person hears the film | Volume (alone) |
| Tool | A view that works on the selection and takes the place of the timeline | Workspace, mode, page, tab |
| All settings | Every setting of the selected thing | Inspector, properties, more |
| The whole film | The view by chapters and scenes | Overview, storyboard |
| Library | Music, sounds, titles and templates to put in a film | Store, browser, assets |
| Settings | The settings of the program | Preferences, options |
| Keys | Keyboard keys for commands, and their sets | Shortcuts, hotkeys, bindings |
| Key set | V-O-U-Y, Final Cut Pro, Premiere Pro, DaVinci Resolve | Preset, keymap |
| An AI | Any program that edits by itself: the built-in one or an agent from outside | Assistant, bot, copilot |
| Claude, GPT, Gemini | The built-in AI, by the family of the model the person connected; "the AI" while none is connected or its family is not known (`ai_state::built_in`). This text and the pictures write Claude | The assistant |
| Agent | An AI that connects from outside (Claude Code, Codex, Cursor) | Client |
| Step | One stage of an AI's work | Task, action |
| Since | The list of what changed while the person was away | Activity, history, log |

### 9.2 Acts

| Word | Means | Not used |
|---|---|---|
| Add footage (Ctrl I) | Bring files into the film | Import media, Choose files, Add media |
| Add a folder (Ctrl Shift I) | Bring a folder in | Import a folder |
| New empty film (Ctrl N) | Start a film with nothing in it | New project, Empty film, New film (as a command) |
| Export | Write the film to a file | Deliver, render, share |
| Search, and the thing | Every search field: "Search footage", "Search titles", "Search effects", "Search sound", "Search looks", "Search notes", "Search the words", "Search keys", "Search the library" | Find in 64 clips, Filter |
| Do or find anything | The field in the bottom line | Find a command |
| Back to the timeline (F5) | The one way out of every tool and view. Settings opened without a film reads "Back to the start page" | Close, Done, Exit, Back to the film |
| Paste settings (Ctrl Alt V) | Put the settings of the copied clip on the selected clips, with a choice of parts | Paste attributes, Copy all to other clips, Copy to other shots |
| Hand to Claude, Hand over | Give a part of the film to an AI | Delegate, assign, start |
| Take back | Take a part back from an AI | Stop, cancel, revoke |
| edits | What an AI does to a part, in every place: "Claude edits scene 33" | builds, works on, has, holds (for the act) |
| Holds | Only the label of the part an AI was given: "Holds: Scene 33" | Has, owns, locked |
| It gets | The setting of the part: The whole film, This scene, These tracks, This range | Scope, Holds (before the hand-over), What I select, A track, A time range |
| It asks | The setting of how often: At every stage, At the start and the end, Never | It asks me, At start and end, Autonomy |
| Allowed, Ask me, Never | The three columns for things outside the film | Without asking, Asks first, It may |
| Pause, Resume | Stop an AI for a while, let it go on | Hold, Continue |
| Keep, Undo, Ask | The three answers to a change of an AI | Accept, Reject, Revert, Approve |
| Undo (Ctrl Z) | Undo the person's own last change | Revert |
| Delete (Del, Backspace) | Remove what is selected. Backspace has no other meaning outside a text field | Remove (for clips) |
| Before, Now, Split | Compare a clip with and without what a tool does | Bypass, Original, Without effects, A and B |
| Fit the timeline (Shift Z) | Show the whole film in the timeline | Show the whole timeline, Zoom to fit |
| Fit the picture (Shift 1); its button reads "Fit" | The picture as large as its place allows | Zoom to fit |
| Large picture (`` ` ``) | Close the sides and fold the tracks | Maximise, Focus mode |
| Open, Fold | A group or a section shows its content or hides it | Expand, Collapse |
| Record a voice (Ctrl Shift R) | | Record a voice-over, Narration |
| Track on, Track back | Follow a thing forward or backward in time | Analyse |
| Reach the target | Bring the film to its loudness target | Normalise |
| Put in step again | Line up the cameras by their sound | Sync |

### 9.3 Names of settings

| Word | Not used |
|---|---|
| Position, Size, Rotation, Opacity | Turn, Scale, Angle, Transparency |
| Font | Typeface |
| Crop | Cut off (for the picture) |
| Clipped | Cut off (for levels) |
| Saturation | Colour (as a setting inside Colour) |
| Highlights, Shadows (rows that change brightness); Dark, Middle, Bright, All (the wheels) | Shadows and Highlights for both |
| Speed, Backwards, New frames | Rate, Reverse, Frame blending |
| Mixes as, Depth, Parent, Matte | Blend mode, 3D |
| Blur of movement | Motion blur |
| Follows the sound, Formula | Audio reactive, Expression |
| Level, Pan, Fade in, Fade out | Volume, Gain (for a clip) |
| Clean speech, Duck music under it | Denoise, Sidechain |
| Loudness target | Normalisation |
| Place (Low, Middle, High, and the distance in %), Width, Lines at most, Letters in a line | Height 62 %, Position (for captions) |
| Words light up as spoken (a switch) | Lights up: Each word, Karaoke |
| Band behind, Edge | Background box, Stroke, Outline |
| Arrives, Leaves | Ease in, Ease out |
| Frames (a row of the film): "24 fps" | 24 frames a second, 24 a second (as a value) |

### 9.4 How things are written

- **A size** is written with the multiplication sign and spaces: "1920 × 1080".
- **Frames a second** is written "24 fps" as a value, in every place. In a sentence the window may say "frames a
  second" without a number.
- **A format for export** is named by its use and its width ("Web, 1920 wide"), never with "1080p".
- **A length** under a minute is "36 s"; from a minute on "1:55"; with frames only as a timecode ("00:12:42:09").
  A change in frames is "+18 frames", "-1 frame": the unit is singular for one.
- **A count** stands after the name of what is counted, in mono `faint` ("Footage 64"), or with its noun in a
  sentence ("30 tracks"). A count is never part of a placeholder. "3 of 9" means: nine in all, the third in the
  order of time is the present one.
- **A scene** is always written with its number and its name ("21 Osprey", "scene 21, Osprey" in a sentence).
- **Footage and clips** are named by the name the person gave them, else by the name of the file without its
  ending. In lists a name is followed by its length.
- **Units**: a space before %, dB, LUFS, LU, s, fps, px, MB. No space before °. A minus is the minus sign.
- **Values that are words** start with a capital letter: "Off", "Each scene", "Rec. 709".
- **A time of day** is written "14:02". A written file reads "51 MB, written at 14:02".
- **Sentences** in the window are short and end with a full stop. Labels and buttons have none.
- **Keys** are written with spaces between their parts ("Ctrl Shift H"), on a Mac with Cmd for Ctrl.

## 10. Keys

### 10.1 Rules

1. **One key, one meaning.** A key does the same thing in every state in which it works. Shift Z fits the timeline
   and nothing else. Backspace deletes and nothing else. Esc leaves what is open or in hand and nothing else.
2. **Keys that type rest while a field is used** (3.13). A letter, a digit or a sign, alone or with Shift, acts as a
   command only while no text field holds the caret. Keys with Ctrl or Alt and F1 to F12 always act.
3. **Hints tell the truth.** A hint or a tip shows a key only when that key works now, and reads it from the key
   set in use. Every state has one list of hints for the time no field is used and one for the time the caret is in
   a field (10.3).
4. **Four key sets.** V-O-U-Y, Final Cut Pro, Premiere Pro, DaVinci Resolve. A set names only what differs from
   V-O-U-Y; a key that a set gives to one command is taken from any other command in that set. So a new key is safe
   only if no set uses it. Keys were checked against the four files in `crates/vv-desk-base/assets/shortcuts/`, with
   the keys of the panels, which `docs/shortcuts.md` does not list.
5. **New things do not use** H alone, the digits 1 to 7 alone, or Esc.
6. Keys in this text are those of the V-O-U-Y set. Ctrl is Cmd on a Mac.

### 10.2 The keys this design adds or changes

Every key in this table was checked in all four sets after merging them as the program does. "Free" means no
command uses it in any set.

| Key | Command | Before | Check |
|---|---|---|---|
| Shift H | Hand over, or take back | new | Free in all four |
| P | Pause or resume the AI | new | Free in all four |
| `/` | Note at this frame | new | Free in all four. (Shift N, drawn in the pictures, is "Turn the row into a graph" in all four) |
| Alt Enter, Alt Shift Enter | Give the AI the first answer, the second answer | new | Free in all four. They act in a field too. A question that is out of sight shows first |
| Ctrl Shift H | Since | "Show what agents did" was Ctrl Shift J, which stays as a second key | Free in all four |
| Shift Space | Play what changed | new | Free in all four |
| Shift U, Shift Q | Undo this change, Ask about this change (Since) | new | Free in all four |
| Shift S | The whole film | new | Free in all four. (Shift Z, drawn in the pictures, is "Fit the timeline" in three sets and stays so) |
| Ctrl 1 to Ctrl 7 | The seven lists of the left side | new | Free in all four |
| Ctrl 0 | Open or close the right side | new | Free in all four. (`[` and `]`, drawn in the pictures, go to the keyframe before and the next keyframe in all four) |
| Ctrl 8 | Library | Ctrl Alt L stays as a second key in the V-O-U-Y set | Free in all four |
| `` ` `` | Large picture | "Maximise the panel", the same key in all four | Same command, new sense |
| F3 | Words | Ctrl Alt T stays as a second key | Free in all four |
| F4 | All settings | new | Free in all four |
| Shift F4 | Effects | new | Free in all four |
| F5 | Back to the timeline | "Edit workspace" | Same key. In the Resolve set it is Shift 4, as before |
| F6, F7, F8 | Colour, Sound, Movement | the workspaces of those names | Same keys. In the Resolve set Shift 6, Shift 7, Shift 5, as before |
| F9, Ctrl E | Export | "Deliver workspace", "Export" | Same keys. In the Resolve set Shift 8; in the Premiere set Ctrl M |
| F11 | Masks and tracking | new | Free in all four. (F10, drawn in the pictures, is "Overwrite" in the Resolve set) |
| Shift C | Cameras | new | Free in all four. (A, drawn in the pictures, is the Selection tool in the Final Cut and Resolve sets) |
| Alt 1 to Alt 9 | Change this part to camera 1 to 9 | new | Free in all four |
| Shift D, Shift W | Before, Split | "Bypass the grade", "Compare with the ungraded picture", the same keys | Same keys. (The backslash, drawn in the pictures, is "Fit the timeline" in the Premiere set) |
| Ctrl Left, Ctrl Right | Fold the group, Open the group | new | Free in all four |
| Ctrl Shift Left, Ctrl Shift Right | Fold all groups, Open all groups | new | Free in all four |
| Ctrl Shift R | Record a voice | no key | Free in all four. Ctrl Alt R still starts and stops the recording |
| Ctrl 3, Ctrl 5 | Effects, the list; Captions, the list | "Show effects" had no key; "Show the captions" keeps Ctrl Alt S as a second key | Free in all four |
| `[`, `]` and Alt `,`, Alt `.` | Go to the keyframe before, Go to the next keyframe | two pairs of commands with the same names | One command each, both keys |

Keys that are not changed and that this text names: Ctrl K (the field; Ctrl Shift P in the Premiere set), Ctrl F
(Search; Ctrl Shift F in the Resolve set), Ctrl J (Ask about the selection), Ctrl I, Ctrl Shift I, Ctrl N, Ctrl O,
Ctrl Z, Ctrl Alt V, Ctrl , and F (full screen), F2 (rename), G (go to a timecode), Shift K, Shift G, Shift Z,
Shift F, Shift 1, Alt Left and Alt Right (nudge), the tool keys and the camera keys 1 to 9.

F1 and F10 are bound to nothing in the V-O-U-Y set. F12 keeps "Place on top from footage".

Result of the check, by the script that also wrote 10.4: in each of the four sets no key belongs to two commands
and no key of this table is taken away by a set (V-O-U-Y 202 commands with keys, Final Cut Pro 199, Premiere Pro
197, DaVinci Resolve 199).

### 10.3 The hints of every state

In a sentence a name longer than 38 letters is cut, so that the keys keep their room. A small window over the film,
such as the undo history, says its name and "Esc close".

The first column is the sentence at the left of the bottom line. Hints are written here with the keys of the
V-O-U-Y set; the window reads them from the set in use. They are cut from the end (3.4). "In a field" is what shows
while the caret is in a text field of that state; a dash means the state has no field.

| State | Sentence | Hints | In a field |
|---|---|---|---|
| Rest, a clip selected | "Osprey, turn, 0:07." | Del delete, Ctrl B cut at the playhead, F4 all settings | A value: "Typing a value." Enter keep, Esc restore, Tab next value |
| Rest, nothing selected | "Nothing selected." | Space play, Ctrl K do or find anything, Shift S the whole film | - |
| Rest, a side closed | as above | the hints above, then Ctrl 1 left side or Ctrl 0 right side | - |
| Large picture | "Large picture." | `` ` `` back, Ctrl 1 left side, Ctrl 0 right side | - |
| A group is open | "Pictures is open. Two empty tracks are folded away." | Ctrl Left fold, Ctrl Right open | - |
| Trim by a drag | "Trim, the rest follows." | Esc cancel, then the keys the drag takes (5.7) | - |
| An end selected | "The end of Osprey, turn." | Alt Left Alt Right one frame, Esc leave | - |
| Moving clips | "Moving 2 clips." | Esc cancel, then the keys the drag takes (5.7) | - |
| A list of the left side has the focus | "Footage, 64." | Enter add at the playhead, Space try it, Ctrl F search | Search: "Searching footage." Down to the results, Esc empty |
| The field | "Do or find anything." | - | Enter do it, Up Down choose, Esc leave |
| A menu is open | the name of the menu | Up Down choose, Enter do it, Esc close | - |
| All settings, Effects | "All settings of Courtyard." | Ctrl Alt V paste settings, F5 back to the timeline | as a value above |
| Colour | "Colour of Colosseum." | Shift D before, Shift W split, F5 back to the timeline | as a value above |
| Sound | "Sound, 6 tracks." | Ctrl Shift R record a voice, F5 back to the timeline | as a value above |
| Movement | "Movement of Wing." | Shift K add a keyframe, `[` `]` keyframe before and next, F5 back to the timeline | as a value above |
| Words, Cut the film | "Words." | Shift Del cut and close the gap, Del cut, Ctrl F search the words, F5 back to the timeline | Search: Enter next, Shift Enter the one before, Esc empty |
| Words, Correct the text | "Correcting the text." | - | Ctrl Z undo, F5 back to the timeline |
| Masks and tracking | "Masks of Osprey." | Enter track on, F5 back to the timeline | as a value above |
| Cameras | "Cameras of The dune." | 1 to 4 cut to that camera, Alt 1 to 4 change this part, Space stop, F5 back to the timeline | - |
| Export | "Export." | Enter export now, Shift Enter add to the queue, F5 back to the timeline | The name: "Naming the file." Enter keep, Esc restore |
| Library | "Library." | Enter add at the playhead, Space try it, F5 back to the timeline | Search: "Searching the library." Down to the results, Esc empty |
| The whole film | "The whole film." | Left Right scene, Enter open, Shift S back to the timeline | - |
| The whole film, a planned scene | "A planned scene." | Left Right scene, Enter write what it is for, F2 name, Shift S back to the timeline | - |
| Settings | "Settings." | Up Down part, F5 back to the timeline | A key being changed: "Press the new key." Esc keep the old one |
| Hand-over sheet | "Handing over scene 21." | focus on a choice: Left Right choose, Enter hand over, Esc cancel | Enter hand over, Shift Enter new line, Tab to the settings, Esc cancel |
| An agent asks for a part | "Codex asks for scene 12." | Left Right choose, Enter give it, Esc not now | - |
| An AI edits | "Claude edits scene 33. Edit there and it is yours again." | P pause, `/` note, Shift H take back | - |
| The AI asks | "Claude asks. The question is at the right." | Alt Enter start, Alt Shift Enter not yet, `/` note, Shift H take back | - |
| The AI is paused | "Claude is paused." | P resume, `/` note, Shift H take back | - |
| Writing a note | - | - | "Writing a note to Claude at this frame." Enter pin it, Esc leave |
| Since | "Since 14:06." | Up Down next change, Enter keep, Shift U undo, Esc close, Shift Space play what changed | - |
| An empty film | "An empty film." | Ctrl I add footage, Ctrl K do or find anything | - |
| The start page | "No film is open." | Ctrl N new empty film, Ctrl O open a film | The request: "Saying what the film should be." Enter start, Shift Enter new line, Esc leave |

No hint in the column "In a field" is a key that types. That is the test for this table and for every hint that is
added later.

### 10.4 The complete list

Every command that has a key in at least one set, as the four sets stand with the keys of 10.2. A column for
another set is empty where that set has the same key as V-O-U-Y. Commands without a key are found by name in the
field and in the menu. After stage 1 this list is written into `docs/shortcuts.md` by `scripts/shortcut-docs.py`,
which must then include the commands of the panels.

**File**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| New empty film | Ctrl N | Ctrl Alt N | Ctrl Alt N | Ctrl Alt N |
| Open a film | Ctrl O |  |  |  |
| Save | Ctrl S |  |  |  |
| Save as | Ctrl Shift S | Ctrl Shift E |  |  |
| Close the film | Ctrl W |  |  |  |
| Add footage | Ctrl I |  |  |  |
| Add a folder | Ctrl Shift I |  | Ctrl Alt I |  |
| Save the current frame | Ctrl Shift E | Ctrl Alt Shift S |  |  |
| Export | Ctrl E |  | Ctrl M |  |
| Film settings | Ctrl Alt P |  |  |  |
| Settings | Ctrl , |  |  |  |
| Quit | Ctrl Q |  |  |  |

**Edit**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Undo | Ctrl Z |  |  |  |
| Redo | Ctrl Shift Z, Ctrl Y |  |  |  |
| Undo history | Ctrl Alt Z |  |  |  |
| Cut | Ctrl X |  |  |  |
| Copy | Ctrl C |  |  |  |
| Paste | Ctrl V |  |  |  |
| Paste and insert | Ctrl Shift V |  |  |  |
| Paste settings | Ctrl Alt V |  |  |  |
| Duplicate | Ctrl D |  | Ctrl Shift / |  |
| Delete | Del, Backspace |  |  |  |
| Ripple delete | Shift Del, Shift Backspace |  |  |  |
| Select all | Ctrl A |  |  |  |
| Select nothing | Ctrl Shift A |  |  |  |
| Select everything after the playhead | Shift A | Ctrl Alt Shift A |  | Y |
| Select the clip at the playhead | D | C |  | Shift V |
| Rename | F2 |  |  |  |

**Clip**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Cut at the playhead | Ctrl B |  | Ctrl K | Ctrl B, Ctrl \ |
| Cut all tracks at the playhead | Ctrl Shift K | Ctrl Shift B |  | Ctrl Shift B |
| Ripple trim start to the playhead | Q | Alt [ |  | Ctrl Shift [ |
| Ripple trim end to the playhead | W | Alt ] |  | Ctrl Shift ] |
| Trim start to the playhead | Alt Q | Alt Shift [ | Ctrl Alt Q | Shift [ |
| Trim end to the playhead | Alt W | Alt Shift ] | Ctrl Alt W | Shift ] |
| Extend edit to the playhead | E | Shift X |  |  |
| Lift | ; | Ctrl Alt Del |  |  |
| Extract | ' | Ctrl Alt Shift X |  |  |
| Close all gaps | Alt Del |  |  |  |
| Switch the clip on or off | Shift E | V |  | D |
| Link picture and sound | Ctrl L | Ctrl Alt L | Ctrl Shift L | Ctrl Alt L |
| Unlink picture and sound | Ctrl Shift L | Ctrl Shift S | Ctrl Alt L |  |
| Group | Ctrl G | Ctrl Alt Shift G |  |  |
| Ungroup | Ctrl Shift G |  |  |  |
| Nest clips | Ctrl Alt N | Alt G | Ctrl Shift N | Ctrl Alt G |
| Add the standard transition | Ctrl T |  | Ctrl D |  |
| Change speed | Ctrl R |  |  | R |
| Freeze frame at the playhead | Shift R | Alt F | Ctrl Alt F |  |
| Move one frame left | Alt Left | , |  | , |
| Move one frame right | Alt Right | . |  | . |
| Move several frames left | Alt Shift Left | Shift , |  | Shift , |
| Move several frames right | Alt Shift Right | Shift . |  | Shift . |
| Move to the track above | Alt Up |  |  |  |
| Move to the track below | Alt Down |  |  |  |
| Insert from footage | , | W |  | F9 |
| Overwrite from footage | . | D |  | F10 |
| Add to the end from footage | Shift F12 | E |  |  |
| Place on top from footage | F12 | Q |  |  |
| Add a title | Ctrl Shift T |  |  |  |
| Add an adjustment layer | Ctrl Alt A |  |  | Alt A |

**Mark**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Mark In | I |  |  |  |
| Mark Out | O |  |  |  |
| Mark the clip | X |  |  |  |
| Clear In and Out | Alt X |  | Ctrl Shift X |  |
| Go to In | Shift I |  |  |  |
| Go to Out | Shift O |  |  |  |
| Add a marker | M |  |  |  |
| Edit the marker | Shift M |  | Ctrl Alt M |  |
| Go to the next marker | Shift Down | Ctrl ' | Shift M |  |
| Go to the marker before | Shift Up | Ctrl ; | Ctrl Shift M |  |

**Playback**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Play or stop | Space |  |  |  |
| Play backwards, faster each time | J |  |  |  |
| Stop | K |  |  |  |
| Play forwards, faster each time | L |  |  |  |
| One frame back | Left |  |  |  |
| One frame on | Right |  |  |  |
| One second back | Shift Left |  |  |  |
| One second on | Shift Right |  |  |  |
| Go to the start | Home |  |  |  |
| Go to the end | End |  |  |  |
| Go to the cut before | Up |  |  |  |
| Go to the next cut | Down |  |  |  |
| Loop | Ctrl / | Ctrl L | Ctrl L |  |
| Mute the monitor | Alt M |  |  |  |
| Go to a timecode | G |  |  | = |

**Tools**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Selection tool | V | A |  | A |
| Smart trim tool | T |  |  |  |
| Blade tool | C | B |  | B |
| Ripple trim tool | B | Alt B |  | Alt B |
| Roll tool | N | Alt N |  | Alt N |
| Slip tool | Y | Alt S |  | S |
| Slide tool | U | Alt D |  | Alt S |
| Range tool | R |  | Shift R | Alt R |
| Hand tool | H |  |  |  |
| Zoom tool | Z |  |  |  |

**Timeline**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Zoom in | =, Ctrl = | Ctrl = |  | Ctrl = |
| Zoom out | -, Ctrl - | Ctrl - |  | Ctrl - |
| Fit the timeline | Shift Z |  | \ |  |
| Zoom to the selection | Shift F |  |  |  |
| Taller tracks | Ctrl Alt = |  |  |  |
| Lower tracks | Ctrl Alt - |  |  |  |
| New sequence | Ctrl Shift N | Ctrl N | Ctrl N | Ctrl N |
| Snapping | S | N |  | N |
| Linked selection | Shift L |  |  | Ctrl Shift / |
| Fold the group | Ctrl Left |  |  |  |
| Open the group | Ctrl Right |  |  |  |
| Fold all groups | Ctrl Shift Left |  |  |  |
| Open all groups | Ctrl Shift Right |  |  |  |

**Views and tools**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Fit the picture | Shift 1 |  |  |  |
| Picture at 100 % | Shift 2 |  |  |  |
| Full screen | F | Ctrl Shift F | Ctrl ` | Ctrl F |
| Large picture | ` |  |  |  |
| Do or find anything | Ctrl K, Ctrl P |  | Ctrl Shift P |  |
| Search | Ctrl F |  |  | Ctrl Shift F |
| Back to the timeline | F5 |  |  | Shift 4 |
| Colour | F6 |  |  | Shift 6 |
| Sound | F7 |  |  | Shift 7 |
| Movement | F8 |  |  | Shift 5 |
| Export, the view | F9 |  |  | Shift 8 |
| Footage, the list | Ctrl 1 |  |  |  |
| Titles, the list | Ctrl 2 |  |  |  |
| Sound, the list | Ctrl 4 |  |  |  |
| Looks, the list | Ctrl 6 |  |  |  |
| Notes, the list | Ctrl 7 |  |  |  |
| Open or close the right side | Ctrl 0 |  |  |  |
| The whole film | Shift S |  |  |  |
| All settings | F4 |  |  |  |
| Effects | Shift F4 |  |  |  |
| Masks and tracking | F11 |  |  |  |
| Cameras | Shift C |  |  |  |

**AI**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Ask about the selection | Ctrl J |  |  |  |
| Since | Ctrl Shift H, Ctrl Shift J |  |  |  |
| Make a picture or a clip | Ctrl Alt I |  |  |  |
| Hand over, or take back | Shift H |  |  |  |
| Give the AI the first answer | Alt Enter |  |  |  |
| Give the AI the second answer | Alt Shift Enter |  |  |  |
| Pause or resume the AI | P |  |  |  |
| Note at this frame | / |  |  |  |
| Play what changed | Shift Space |  |  |  |
| Undo this change (Since) | Shift U |  |  |  |
| Ask about this change (Since) | Shift Q |  |  |  |

**Effects and settings**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Search effects | Ctrl Shift F |  |  |  |
| Use the last effect again | Ctrl Alt Y |  |  |  |
| Put the last effect on an adjustment layer | Ctrl Alt Shift Y |  |  |  |
| Effects, the list | Ctrl 3 |  |  |  |
| Turn the row into a graph | Shift N |  |  |  |
| Keyframe the position | Alt P |  |  |  |
| Keyframe the size | Alt S |  |  |  |
| Keyframe the rotation | Alt R |  |  |  |
| Keyframe the opacity | Alt T |  |  |  |
| Reset the transform | Alt Shift R |  |  |  |
| Fit the picture into the frame | Alt F |  |  |  |
| Fill the frame with the picture | Alt Shift F |  |  |  |
| Add a rectangle mask | Ctrl Alt M |  |  |  |
| Add an ellipse mask | Ctrl Shift M |  |  |  |

**Colour**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Before | Shift D |  |  |  |
| Copy the colour settings | Alt C |  |  |  |
| Paste the colour settings | Alt V |  |  |  |
| Keep this frame as a still | Alt Shift I |  |  |  |
| Split | Shift W |  |  |  |
| Match to this frame | Alt Shift G |  |  |  |

**Sound**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Mute the track | Alt Shift M |  |  |  |
| Solo the track | Alt Shift S |  |  |  |
| Write fader moves as keyframes | Alt Shift W |  |  |  |
| Bring the film to the loudness target | Ctrl Alt Shift L |  |  |  |
| Record a voice | Ctrl Shift R |  |  |  |
| Start or stop recording | Ctrl Alt R |  |  |  |
| Clean up the speech of the selected clips | Alt Shift C |  |  |  |
| Mark the beats of the music | Ctrl Alt B |  |  |  |

**Movement**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Move the layer up | Ctrl ] |  |  |  |
| Move the layer down | Ctrl [ |  |  |  |
| Add or remove a keyframe | Shift K |  |  |  |
| Go to the keyframe before | [, Alt , |  |  |  |
| Go to the next keyframe | ], Alt . |  |  |  |
| Rows or curves | Shift G |  |  |  |

**Words and captions**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Words | F3, Ctrl Alt T |  |  |  |
| Captions, the list | Ctrl 5, Ctrl Alt S |  |  |  |
| Make captions from speech | Ctrl Alt C |  |  |  |
| Add a caption at the playhead | Ctrl Shift C |  |  |  |
| Find and replace in the text | Ctrl Alt F |  |  |  |
| Clean up the speech | Ctrl Alt U |  |  |  |

**Cameras**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Cut to camera 1 to 9 | 1 to 9 |  |  |  |
| Change this part to camera 1 to 9 | Alt 1 to Alt 9 |  |  |  |

**Export**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Add the export to the queue | Ctrl Alt E |  |  |  |
| Show the export queue | Ctrl Alt Q |  |  |  |

**Library**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Library | Ctrl 8, Ctrl Alt L | Ctrl 8 | Ctrl 8 | Ctrl 8 |

**Help**

| Command | Key | Final Cut Pro set | Premiere Pro set | DaVinci Resolve set |
|---|---|---|---|---|
| Keys | Ctrl Alt K |  |  |  |

## 11. Where every ability of version 0.1.0 lives now

Nothing that version 0.1.0 can do is lost. The second column names the place in 0.1.0 and the folder or file that held
it under `crates/vv-desktop/src/` then. `docs/architecture.md` says which crate holds each of them today. Each panel
folder and each page of the code appears at least once.

| Ability | In 0.1.0 (code) | Now |
|---|---|---|
| The five workspaces: Edit, Colour, Sound, Motion, Deliver | Switch in the top bar, F5 to F9 (`shell.rs`, `layout.rs`, `state.rs`) | Gone. The same keys open a tool on what is selected: F6 Colour, F7 Sound, F8 Movement, F9 Export. F5 goes back to the timeline |
| Docking: move, split and tab panels; reset the panels | Every workspace (`layout.rs`, `ui/split.rs`, `ui/tabs.rs`) | Gone. One frame (section 3). The person changes the height of the timeline, closes sides and pins them |
| Footage: folders, search, add | Edit, left, Browser (`panels/browser.rs`) | Left side, Footage (Ctrl 1), "Search footage", "Add footage" (Ctrl I) |
| Facts of a file | Browser, File (`panels/inspector/facts.rs`) | Select it in Footage: the right side shows its facts, "Show in folder" and "Find the file again" |
| Missing files and light copies | Browser menus | A message when the film is opened says how many are missing and has "Look in a folder" (also in the field); the `peak` dot on the file and its clips; "Find the file again" in the right side; "Make light copies" in the menu and the field; named in the export check |
| Library: music, sounds, titles, templates, favourites, own files | Edit, left, Library (`panels/library/`) | Left side, Titles (Ctrl 2) and Sound (Ctrl 4), for quick use; the whole Library (Ctrl 8) in the place of the timeline |
| Try a library thing; add at the playhead | Library, Listen and Preview | Space plays the chosen thing in the picture; Enter or "Add at the playhead" adds it; a drag puts it at a place |
| Effects and transitions to choose from, with previews | Edit, left, Effects (`panels/effects/`) | Left side, Effects (Ctrl 3), with Moves as a part; a drag onto a clip or into the row of Effects; Space tries it |
| Settings of a clip: position, size, rotation, opacity, crop, mix, fonts | Edit, right, Inspector (`panels/inspector/`) | Right side: the few most used, each typeable. All settings (F4): every one, in columns |
| The effects of a clip: order, on and off, presets | Inspector, stack (`panels/inspector/stack.rs`, `presets.rs`) | Effects (Shift F4): the row of effects; a drag reorders; "Save these as a preset". Named with switches in All settings |
| Paste attributes | Ctrl Alt V | "Paste settings", the same key, with a choice of parts; in the head of All settings, Effects and Colour |
| Speed, backwards, frame blending, speed ramps | Inspector, speed; Ctrl R (`panels/inspector/speed.rs`, `ramps.rs`) | Right side, Speed. All settings, column Clip: Speed, Backwards, New frames, Speed curve. A ramp is a curve in Movement. Ctrl R stays |
| Node graph | Colour, Nodes (`panels/nodes/`) | Effects shows the graph in place of the row when a clip has branches; "Turn the row into a graph" (Shift N), "Show it as a row" |
| Colour: wheels, curves, by hue, one colour, detail, match | Colour (`panels/colour/`) | Colour (F6): the parts as words in its head |
| Looks and look files | Colour, left (`panels/looks/`) | Left side, Looks (Ctrl 6); "From a file (.cube)"; "Save as a look" in the menu of Colour |
| Stills and comparing | Colour, Stills (`panels/colour/stills.rs`, `compare.rs`) | Saved looks carry their picture; "Before" (Shift D) and "Split" (Shift W) in the time row; the row of neighbouring clips in Colour |
| Scopes | Colour, right (`panels/scopes/`) | Right side while Colour is open: one scope with a choice of its kind and the measured numbers |
| Green screen | Colour key and effect (`panels/colour/key.rs`) | Colour, One colour; and the effect "Green screen" in Effects. "Picture shows: This step" shows the matte |
| Mixer: level, mute, solo, effects of a track, meters | Sound, mixer (`panels/mixer/`) | Sound (F7): one row for each track in its group. The level display stays in the bottom line everywhere |
| Pan | Mixer strip | All settings of the track or clip, column Sound |
| Level changes over time | Mixer, automation (`panels/mixer/automation.rs`) | The line on each sound clip in Sound; "Write fader moves as keyframes" keeps its key |
| Speech: clean, level, warmth | Sound, Speech (`panels/sound/speech.rs`) | Right side of a voice clip: Clean speech with Amount and Warmth; the rest in All settings |
| Mix: ducking, equaliser, compressor, reverb, limiter | Sound, Mix (`panels/sound/mix.rs`, `panels/mixer/effect.rs`) | Right side: Duck music under it. The effects of a track are named in its row and open in Effects |
| Loudness: measure, targets, reach the target | Sound, Loudness (`panels/mixer/loudness.rs`) | Head of Sound and the curve under it; Loudness target and "Reach the target" in the right side; checked again in Export |
| Music: make, fit, cut to the beat | Sound, Music (`panels/sound/music.rs`) | Left side, Sound: Music in this film, Make music; "Mark the beats of the music" and "Cut to the beat" by name in the field |
| Sound effects | Sound, Sounds (`panels/sound/effects.rs`) | Left side, Sound, and the Library |
| Record a voice | Sound, Record (`panels/sound/record.rs`, `capture.rs`) | Left side, Sound: Record a voice (Ctrl Shift R); the red dot while it records |
| Read text aloud | Sound, Read (`panels/sound/read.rs`) | Left side, Sound: Read text aloud |
| Layers and ready moves | Motion, Layers and Moves (`panels/layers/`) | Movement (F8): the layers as the list at its left. Moves are in the left side under Effects. A title with layers is one clip (5.5) |
| Keyframes: rows, curves, easing | Motion (`panels/keyframes/`) | Movement: "Rows, Curves"; Arrives and Leaves in the right side and the handles on the curve |
| Path of a movement on the picture | Motion, monitor (`panels/keyframes/path.rs`) | The picture shows it with the switch "Path" |
| Blend, parent, matte, depth, motion blur | Motion, side | Blur of movement in the right side of Movement; Mixes as, Depth, Parent and Matte in All settings, column Picture |
| Expressions and following sound | Motion | Right side of Movement: Formula, Follows the sound |
| Masks | Inspector and Colour (`panels/inspector/commands.rs`) | Masks and tracking (F11); "Add a rectangle mask" and "Add an ellipse mask" keep their keys |
| Tracking and steadying | Inspector and Motion | Masks and tracking: Follows, "Track on", "Track back", how sure the track is, Steady the shot |
| Captions: make, lines, style, languages | Edit, Captions (`panels/captions/`) | Words (F3); styles in the left side, Captions (Ctrl 5); settings in the right side |
| Transcript: search words, cut by words | Captions, Transcript (`panels/captions/transcript.rs`) | Words: "Cut the film" and "Correct the text"; "Search the words"; Shift Del cuts and closes the gap |
| Several cameras | Edit, keys 1 to 9 (`commands.rs`, `edits.rs`) | Cameras (Shift C); 1 to 9 cut as before; Alt 1 to Alt 9 change a part |
| Export presets | Deliver (`panels/export/`) | Export (F9, Ctrl E), column Format; "All formats and your own" |
| Name, place, size, quality, part of the film | Deliver | Export, column File; frames a second and one file for each marker under "More" |
| Picture, colour, sound, captions and file details | Deliver, sections | Export, "More"; Captions and Loudness are rows of the column File |
| Checks before export | Deliver (`panels/export/plan.rs`) | Export, column Checked before writing, with marks on the strip |
| Timeline for another editor | Deliver | Export, the format "For another editor" |
| Save this frame; collect the files of the film | Deliver | Menu and the field. "Save the current frame" keeps its key |
| Export queue | Deliver, queue (`panels/queue/`) | Export, column Queue; progress of a running export as the state in the top bar |
| Assistant: chat, activity, approvals, preview | Edit, right, Assistant (`panels/assistant/`) | No chat column. The field takes a request. Steps, Pause and Take back in the right side (7.4). Since (7.8). Questions as 7.4 and 7.9 say |
| Make a picture or a clip, music, a voice | Assistant, Generate (`panels/assistant/generate.rs`) | "Make a picture or a clip" (Ctrl Alt I) at the end of the Footage list and in the field; Make music and Read text aloud in the Sound list |
| Edits by name: make a film, clean speech, cut by words, captions, highlights, reframe, film check | Assistant and menus (`panels/assistant/words.rs`) | Each by name in the field. Results stay in their tool: speech in Sound, words in Words, the film check in Export. "Make a first cut of the footage", "Find the best moments" and "Make a tall copy for phones" (square, wide) are found in the field and stand under Tools in the menu. What they make opens as a sequence of its own, and the open one is not touched |
| Agents: let them connect, address, key, set-up | Edit, right, Connections; Settings (`panels/connections/agents.rs`) | Settings (Ctrl ,), Connections |
| The model of the built-in AI | Connections, Providers (`panels/connections/services.rs`) | Settings, Connections, The built-in AI |
| Servers and services with keys | Connections, Servers (`panels/connections/servers.rs`) | Settings, Connections, Servers the AI may use |
| Permissions, rules for one agent, folders, spending | Connections, Permissions (`panels/connections/permissions.rs`, `question.rs`) | Settings, Control: It gets, It asks, and the table Outside the film with Budget, rules and folders |
| Shortcuts with sets, search, reset | Settings, Shortcuts (`settings.rs`, `keymap.rs`) | Settings, Keys |
| Editing settings | Settings, Editing | Settings, Editing |
| Sound output | Settings, General | Settings, Sound output |
| Light and dark; pictures and sound on clips | Settings, General | Settings, Look and size |
| Cache, light copies, about | Settings | Settings, Storage and About |
| The picture: play, full screen, fit, compare | Centre of every workspace (`panels/monitor.rs`) | The picture with the time row under it; a tool adds at most two switches there |
| Timeline, its tools and track heads | Edit, bottom, with a row of tools (`panels/timeline/`) | The timeline of section 5. Tools by key and menu. A tool view takes its place and F5 brings it back |
| Markers | Timeline and list | Left side, Notes (Ctrl 7); ticks on the strip; M adds one |
| History | Menu and panel | Undo and redo in the top bar; "Undo history" (Ctrl Alt Z) as a list in the menu; Since for what an AI did |
| Nested clips | Timeline menu | Menu of a clip; a title with layers is such a clip; "Open as a flat clip" in Cameras |
| Several sequences in one film | Menu, Ctrl Shift N | The name of the open sequence after the name of the film (3.5); "New sequence" keeps its key |
| Find a command | Ctrl K (`palette.rs`) | The field "Do or find anything", the same key |
| Start page: recent films, samples, templates, a new film with its format | Start page (`dashboard.rs`, `samples.rs`, `templates.rs`, `new_project.rs`) | Start page (8.2); the format of a new film is chosen in the empty film (8.1); templates are in the Library |
| Open, save, save as, a film that was not saved | Menu (`files.rs`, `file_dialog.rs`) | Menu and keys as before; the line on the start page (8.2) |
| Full menus in a menu bar | Top bar (`shell.rs`) | One menu button with every command; the Mac's own menu bar on a Mac |
| Colour labels of clips | Timeline (`theme.rs`) | The label keeps its number in the film file. It has no colour now (section 14) |

## 12. What GPUI 0.3 cannot do, and what is done instead

Each line was checked in the source of gpui 0.3.0 by the first author of these rules.

| The design would like | GPUI 0.3 | Done instead |
|---|---|---|
| A pointer of its own for each tool | `CursorStyle` has only the system's pointers | The system's pointers where one fits; the tool is named in the bottom line |
| Letter spacing (`ls-num`) | None | Not used. Mono numbers use tabular figures |
| An outline around a thing | `Style` has no outline | A `BoxShadow` with spread and no blur: focus, selection, the edges of AI lines |
| Lines of 1.5 px | They fall between device pixels at a scale of 1 | `bw-focus` is 2 device pixels at a scale of 1 and 3 at a scale of 2 |
| Gradients with several stops | `linear_gradient` has two stops | The frame has no gradients. The fade at the end of a scrolling list uses two stops. The ring of a colour wheel is an image (`ui/wheel.rs`) |
| Regions that grow and shrink smoothly | Animating sizes lays the window out again at every frame | Sizes change at once and content fades (2.9) |
| Less motion from the system | `App::reduce_motion` is not set from the system | The program's own setting "Less motion" |
| One call for the size of the whole interface | `set_scale_factor` is for tests; `set_rem_size` changes only rems | Two sets of sizes in the theme (2.6), chosen by the window and the setting "Size" |
| A title on the timeline in the font of the film | The window knows only the fonts of `assets.rs`; film fonts live in vv-render | Title clips are written in Geist. The film's font is seen in the picture |
| A native menu bar on Linux and Windows | None | The menu button |

Possible as drawn, and used: dashed edges and dashed painted lines, a background behind one run of text, drawing
an image into bounds with a mask (Before and Now), several shadows on one thing, opacity, a hover that shows a
child (`group_hover`), a focus that shows only when it came by key (`focus_visible`), text cut with an ellipsis,
files dropped from the system.

## 13. Where a picture differs from the text

The text wins. The pictures were drawn before the last decisions.

**All pictures**

- The left side has a word with a chevron ("Footage") in place of the row of seven icon tabs (3.6).
- The right side of the frame ends with "All settings F4" only. The five tools under it are missing (3.8).
- Keys are set in Geist Mono, and some words are (file names, addresses, "Rec. 709"). Geist Mono is for numbers and
  timecodes only (2.5).
- The level display has a speaker icon and shows "-7.4 dB" while nothing plays. It has no icon and shows nothing
  then (3.10).
- The title clip on the timeline ("Osprey") is set in a serif font. It is Geist (5.6).
- Search fields read "Find in 64 clips". They read "Search" and the thing, and the count stands by the name of the
  list (3.6).
- The window buttons of Linux and Windows are not drawn (3.5).
- Clips on the timeline are 1.5 apart. They are 1 apart (5.6).
- A chosen segment is white in some pictures. It is `raise` (2.4).
- The name lines of the frames and all hints show keys as they were first chosen. The keys of section 10 are right.

**By picture**

| Picture | Shows | The text says |
|---|---|---|
| 01, 02, 03 | The two frames in the middle of the stage, the time row far under them; the source line under each frame | The frames stand on the time row; the source line is above each frame, under its name line (3.2) |
| 01 | "Rotation" here, "Turn" in 20 and 24; Out 12:42:09 with Length 6:21; hint "Left Right one frame" | Rotation everywhere; Length 6:22; the nudge keys trim (5.7) |
| 02 | Eight rows of settings; Voice with a level line and Music and Sound without; "Esc cancel" cut from the hints | Rows are cut by fit; the three level lines stay or leave together; Esc is the last hint to be cut |
| 04 | A small grey icon in each corner; frames not larger; the time row far under them | A button of 28 with a tip and a key; the picture box grows; the frames stand on the time row (3.11) |
| 05 | Sides wider than in 01; the first open track lower than a picture lane; two empty lanes | Sides keep their width; the first track is large; empty neighbours are one lane (3.2, 5.3) |
| 06 | Settings in the middle, picture at the right, no length or "Fit" in the time row; "Font Geist Black", "Height 62 %", "Lights up: Each word" | The right side is at the right edge (3.12); the time row follows 3.4; the rows of 6.6 |
| 07 | Four invitations to add footage, three of them words in the lanes; "24 frames a second"; "Write or open a script"; no level display; the field open by itself | One invitation (8.1); "24 fps"; no script; two empty bars; the field is closed |
| 08 | No bottom line; no label on the request box; "Choose files"; "Empty film" | The bottom line is there; the label stays; "Add footage"; "New empty film" (8.2) |
| 09 | The lists as a menu with the hint "[ close the side" | Icon tabs; the key of the open list closes the side (3.6) |
| 10 | "Shift Z back to the timeline"; "Shots" | Shift S; "Clips" (6.11) |
| 11 | "Whole film, Scene 21, A track, A time range"; the chosen segment white; hints "Left Right choose" and "Shift H close" with the caret in the field | "The whole film, This scene, These tracks, This range"; chosen is `raise`; the hints of 7.2 |
| 12, 13, 14 | "Claude builds scene 33"; "from your script, page 11"; "Claude holds scene 33" in the hints; marks at the top right of voice clips; the answer to a note filled yellow; no pin in the right side | "Claude edits scene 33"; the request of the person; marks at the top left; the answer in `ai` text; the pin stays (7.1 to 7.6) |
| 13 | The last step missing without a sign | Steps fold into rows that count them (7.4) |
| 15 | The hint "P resume" while a note is written | No key that types is shown there (7.6) |
| 16 | "Backspace undo", "Shift Z timeline"; "Your scenes 7, 21 and 30 were not touched"; scene 40 without a name; "No fish in your footage"; six clips that sum to 37 s under 0:36; small pictures of two sizes | Shift U and Shift Q; "It did not touch the scenes you edited"; number and name always; true numbers; one size (7.8) |
| 17 | "Copy to other shots"; wheels named Shadows, Middle, Highlights; a row "Colour"; "Cut off"; keys `\` and Shift `\`; no "All settings" in the right side | "Paste settings"; Dark, Middle, Bright; "Saturation"; "Clipped"; Shift D and Shift W; the end of 3.8 (6.3) |
| 18, 19 | Red stretches (kept, 2.4); the 0 of the scale squeezed; "Reach the target" outlined; ten rows in the right side; in 19 "All settings" and the part "Sounds" missing | Labels of a scale never touch; a `Soft` button; at most eight rows; nothing leaves without a sign (6.4) |
| 20, 21 | "Turn", "Typeface"; "Add a key", "Key 2 of 3"; curves of different units on one scale; in 21 a layer and "Formula" missing and a tick under the label of the ruler | "Rotation", "Font"; "Add a keyframe", "Keyframe 2 of 3"; each curve to its own range; "3 more"; the ruler of 5.1 (6.5) |
| 22 | "Typeface"; "3 of 9" with the playhead on the fourth hit; two search fields; eleven rows | "Font"; the count of 6.6; one search field; at most eight rows |
| 23 | A red weak stretch; key F10 | Dashed in `text`, "Look here"; F11 (6.7) |
| 24 | One view "All settings" with the clip's columns and its effects; "Copy all to other clips"; "Turn"; "Cut off"; "Depth off"; rows of 26; the right side as a list of links without Out | Two tools, All settings and Effects (6.1, 6.2); "Paste settings"; "Rotation"; "Crop"; "Off"; rows of `h-row`; the right side of 3.8 |
| 25 | "Light runs from left to right"; "All settings of the clip F4" | "Effects work from left to right."; the row of the open tool is drawn as open (6.2) |
| 26 | Key A; "-1 frames"; "Press a key" for Cameras in 29 | Shift C; "-1 frame" (6.8) |
| 27, 28 | "Close F5"; Export in the top bar grey; "Web, 1080p" with 1920 x 804; "24 a second"; "51 MB, 14:02"; in 28 "1 thing to look at first" and "All formats and your own" missing | "Back to the timeline"; drawn as open; "Web, 1920 wide"; "24 fps"; "51 MB, written at 14:02"; those two rows are fixed (6.9) |
| 29 | Several parts on one page; "Permissions" with "It gets: What I select, A scene, A track, The whole film", "It asks me: At every stage, At start and end, Never" and a table "It may: Without asking, Asks first, Never"; white squares for connected agents; Size "Small, Normal, Large, Larger"; "Back to the film"; "-∞ dB" | One part at a time; "Control" with the wording of section 7 and the table "Outside the film: Allowed, Ask me, Never"; a check and "Connected"; Size "Compact, By the window, Roomy"; "Back to the timeline"; an empty meter (6.12) |
| 30 | The left side open with its own search; nine title cards alike; names cut; no key | The left side is closed; each card shows the title itself; two lines; Ctrl 8 (6.10) |

**`tokens.css`.** Its values are those of section 2, and its comments follow this text. The pictures were drawn with
two lighter wave greys in light (`w2`, `w3`).

## 14. Not decided

1. **Two wave greys in light.** Decided: `w2` `#6b6b6b` (3.80 on its tint) and `w3` `#777777` (3.19), so that every
   wave is over 3.0.
2. **Larger text for weak eyes.** The setting "Size" chooses between the two sets of sizes. A third set with
   larger text does not exist yet.
3. **Labels of clips.** Version 0.1.0 gave clips one of several colours by hand. The number stays in the film
   file. Whether labels return as names without colour is open.
4. **Things that were not drawn** and are built from the text alone: the menu of the menu button, the six lists
   of the left side other than Footage, the tools Effects and All settings as two views, Curves, By hue, One
   colour, Detail and Match in Colour, Rows in Movement, "More" in Export, the parts of Settings below Look and
   size, handing over tracks or a range, two AIs at once, the moment the person edits inside a held part, every
   state under the pointer and during a drag, the views in light other than 03 and 14, the tools in a small window
   other than Sound, Movement and Export, and all of the Mac. Each needs a picture from the built window before it
   counts as done.
5. **The name beside the tabs.** At the least width of a side the name of the open list stands under the seven
   tabs, not beside them (3.6). If it must stand beside them in every case, `w-side-min` has to grow to 280, which
   makes the picture of a wide film 112 narrower at 1680 x 1050.
6. **Keys during a drag.** Whether a key changes a drag while it runs (the kind of trim, snapping) depends on what
   the timeline code takes during a drag. The hints show such a key only if it acts (5.7). Which keys those are
   has to be read from the code when the timeline is rebuilt.
7. **What an edit inside a held part takes back.** 7.7 says: the scene around the edit, or the clips touched and
   their time. Stage 2 has to confirm that this can be done safely while an AI writes.
