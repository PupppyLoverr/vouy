# Features

Every line is something the program does today. *In the window* says where a person finds it, *Tools* what an agent calls for the same thing. All of it works without a network and without an account, except where a line says so.

What is missing or limited is in [roadmap.md](roadmap.md). All effects, transitions, generators and library items by name are in [reference.md](reference.md).

## Editing

![The window: footage on the left, the film in the middle, the timeline with its groups below](images/edit.jpg)

| Feature | In the window | Tools |
|---|---|---|
| Any number of picture, sound and caption tracks | Timeline | `track_edit`, `clip_add` |
| Insert, overwrite, three-point and four-point edits | Footage, keys `,` `.` F12 and Shift+F12 | `clip_add` |
| Ripple, roll, slip and slide, frame by frame, and one smart tool that picks the right one | Timeline tools | `clip_trim` |
| Snapping, linked picture and sound, groups | Timeline | `clip_update` |
| Nested clips, and camera clips put in step by sound | Ctrl+Alt+N, Cameras (Shift+C) | `clip_group`, `multicam_create` |
| Speed curves, reverse, freeze frames, optical flow | Ctrl+R, All settings, Movement | `clip_speed` |
| Light copies of heavy films, made by themselves, and a lower picture quality while you edit | Footage, menu | `media_proxy` |
| Undo of the last 500 steps while the film is open, each with who made it. Agents take back only their own | Undo history (Ctrl+Alt+Z) | `undo`, `history` |
| Copies of unsaved work, recovery after a crash | Start page | `project_recent` |
| Missing files are found again, a film with all its footage in one folder | Footage, Export, menu | `media_relink`, `project_collect` |

## Motion and effects

![Movement: the layers of a title and their keyframes](images/motion.jpg)

| Feature | In the window | Tools |
|---|---|---|
| Keyframes on every setting, in rows and as curves with handles | Movement (F8) | `animate` |
| Paths of movement on the picture | Movement, "Path" | `animate` |
| Formulas, and settings that follow the sound | Movement, right side | `animate`, `follow_sound` |
| Masks: rectangle, ellipse, drawn path, subject, a face, another clip | Masks and tracking (F11) | `mask_edit` |
| Tracking of points, planes and faces, and steadying | Masks and tracking | `track_motion`, `stabilise` |
| Green screen, and background removal without one | Effects | `effect_add` |
| 3D layers, cameras, motion blur, particles | Movement, All settings | `clip_add`, `clip_update` |
| A graph of effects for each clip | Effects (Shift+F4) | `graph_set` |
| Titles with letter, word and line animation, shapes, counters, charts, device frames | Titles, Library (Ctrl+8) | `title_add`, `clip_add` |
| Titles drawn again for another shape of the film, or with other words and colours | | `title_redraw` |

## Colour

![Colour: looks, neighbouring clips, wheels and a scope](images/colour.jpg)

| Feature | In the window | Tools |
|---|---|---|
| Wheels, curves, curves by hue, colour key, detail | Colour (F6) | `effect_add` |
| Looks, also from files (.cube) and from a grade of your own | Looks (Ctrl+6) | `look_apply` |
| Waveform, parade, vectorscope, histogram | Colour, right side | `view_frame` |
| Matching a clip to another one, stills, before and after | Colour, Looks | `color_match` |
| HDR films (HLG and PQ) with conversion in both directions | Right side of the film, Colour | `sequence_update` |

## Sound

![Sound: the tracks, their levels and the loudness of the film](images/sound.jpg)

| Feature | In the window | Tools |
|---|---|---|
| Levels, effects, level changes over time and meters for each track | Sound (F7) | `sound_level`, `sound_effect_add` |
| Loudness by EBU R 128, and export to a target | Sound, Export | `sound_measure`, `export` |
| Noise removal, voice clean-up, ducking | Sound, right side | `sound_effect_add`, `music_duck` |
| Room echo: lowers the tail of a room behind a voice while the film plays, without a model | List Effects, "Sound, clean-up" | `sound_effect_add` |
| Music and sound effects composed on this computer | List Sound, Library | `music_make`, `sound_add` |
| Narration with a local voice (one download) | List Sound, "Read text aloud" | `voice_make` |

## Smart edits

![A part of the film is handed to the AI: what it gets, how often it asks and what it should do](images/assistant.jpg)

Each gives a plan first, is one undo step, and leaves ordinary clips and keyframes behind.

| Feature | Tools |
|---|---|
| A complete first film from one sentence, with music, titles, transitions, sound design and a grade | `film_make`, `ask_editor` |
| A film without footage: a script becomes drawn cards with a voice, in several shapes at once | `film_make` |
| Recipes for 27 kinds of film as text files, and five for an AI alone. Own ones can be added | `recipe_list`, `recipe_get`, `recipe_save` |
| Charts from a CSV file or pasted rows, which can be drawn again when the file changes | `chart_make`, `table_read` |
| Shots found and judged, search by what is said or seen | `media_analyse`, `media_search` |
| Several pictures at once: side by side, one above the other, small in a corner, thirds, one large and two small, grid | `layout_apply` |
| Speech in 99 languages written down, with the language found first (one download). 16 were [measured](speech.md) | `media_transcribe` |
| Editing by the words that are spoken | `words_cut`, `words_move` |
| Pauses, filler words and repeated takes cut out | `speech_clean` |
| Captions timed by word. Another language gets a track of its own. A connected language model can translate | `captions_make` |
| Cuts on the beat, highlights, B-roll by meaning | `cut_to_beat`, `highlights`, `b_roll` |
| Vertical and square versions that follow the subject | `reframe` |
| Sound design on transitions and titles | `sound_design` |
| A check for mistakes before export | `film_check` |
| For the upload: chapters with times, the transcript, credits and frames for the cover, to copy and to save. Nothing is sent | `publish_text` |
| A shot list with prompts from a script | `storyboard` |

## Agents, services and other programs

![Settings, Connections: the agents of this computer and the model of the built-in AI](images/agent.jpg)

| Feature | Where |
|---|---|
| MCP server with tools, live resources and prompts, by standard input and HTTP, in the open window or without one | [mcp.md](mcp.md) |
| Permissions per agent, questions before anything is replaced, sent or paid for, a budget | Settings, Control |
| Agents of this computer, set up from the window, with a key for each | Settings, Connections |
| What an AI changed: before and now, keep, undo, ask, play only what changed, versions of the film | Since, Ctrl+Shift+H |
| Other MCP servers inside the editor, also with OAuth | Settings, Connections |
| Video, picture and voice services with your own key, such as Runway, Higgsfield, ElevenLabs and Fish Audio. Not tried with a real account yet | Settings, Connections |
| Export: H.264, ProRes, DNxHR, VP9, GIF, stills, sound only, HEVC and AV1 with a suitable graphics card | Export (F9) |
| A queue with several versions of one film. What was not done when the app closed waits there after the next start | Export (F9) |
| A film that is exported again after a small change makes only the parts that look different | Export (F9) |
| An export that makes no progress for a minute names the clip and the time. It can be stopped, and the queue goes on | Export (F9) |
| FCPXML, Final Cut Pro 7 XML, EDL, OpenTimelineIO, SRT, VTT and ASS, both ways | File |
| Start timecode, date and reel of a recording, read from MOV, MP4, MXF, broadcast sound files and the notes of Sony cameras. Timeline files carry the timecode and the reel | File, Import |
| Scripts that make whole films from the command line | `vouy-video run` |
