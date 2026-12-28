# User manual

V-O-U-Y VIDEO is a video editor that works on your computer. Your files stay where they are. Nothing is sent anywhere unless you connect a service and use it.

- [Start](#start)
- [The window](#the-window)
- [Footage](#footage)
- [Editing](#editing)
- [Speed](#speed)
- [Transitions and effects](#transitions-and-effects)
- [Movement](#movement)
- [Titles, words and captions](#titles-words-and-captions)
- [Colour](#colour)
- [Sound](#sound)
- [Edits by the AI](#edits-by-the-ai)
- [Connecting agents and services](#connecting-agents-and-services)
- [Export](#export)
- [Films, copies and recovery](#films-copies-and-recovery)
- [When something does not work](#when-something-does-not-work)

All keys are in [shortcuts.md](shortcuts.md). Every command also has a name. Press Ctrl+K and type a part of it.

## Start

Open the app. The start page takes footage, makes an empty film, opens a recent one, or opens a sample. The first clip you put into an empty film gives the film its size and frames a second. A message says so and has "Undo".

A first film in one minute:

1. Drop some files into the window, or press Ctrl+I. A film is made around them.
2. Press Enter, or "Put it in the film" in the picture. With several files it reads "Put all 5 in the film".
3. Play with Space. Stop where a clip gets boring and press W. The rest of that clip goes and the gap closes. Q does the same for the beginning.
4. Press Ctrl+E, then Enter. "Place" says in which folder the film is written. You can go on editing meanwhile.

## The window

![The window in light colours](images/light.jpg)

There is one window for everything.

- **The picture** is in the middle, with the time and the play buttons under it.
- **The left side** has seven lists: Footage, Titles, Effects, Sound, Captions, Looks and Notes. Ctrl+1 to Ctrl+7 open and close them.
- **The right side** shows what is selected and its most used settings. Below them stand the tools, in a small window as one row of signs. Ctrl+0 opens and closes it. Tab goes from value to value, and a digit starts typing.
- **The strip** shows the whole film to scale. The frame on it is the part that the timeline shows. Drag the frame to move along the film.
- **The timeline** is at the bottom. Its tracks stand in groups: Captions, Titles, Looks, Pictures, Voice, Music and Sound. A click on the name of a group opens it.
- **The bottom line** says what is selected and which keys help now. In its middle is the field "Do or find anything" (Ctrl+K). Type a part of a name to find a command, an effect, a title, a look, a clip, a file, a marker or a setting. Other words work too: "split" finds "Cut at the playhead". Enter does it.

**Tools.** A tool takes the place of the timeline and works on the selected clip, or on the clip at the playhead when none is selected. F5 always brings the timeline back.

| Tool | Key |
|---|---|
| All settings | F4 |
| Effects | Shift+F4 |
| Colour | F6 |
| Sound | F7 |
| Movement | F8 |
| Words | F3 |
| Masks and tracking | F11 |
| Cameras | Shift+C |
| Library | Ctrl+8 |
| Export | F9 or Ctrl+E |

Drag the line above the timeline to change its height. The pin keeps a side open. The key ` closes the sides and makes the picture large, and back. Shift+S shows the whole film by chapters and scenes.

Hold the pointer over a button to see its name and key. A button that is off says why.

## Footage

Add files with Ctrl+I and a folder with Ctrl+Shift+I, or drop them into the window. V-O-U-Y VIDEO does not copy them. It remembers where they are.

The app then looks at the footage in the background: shots, faces, silence, beats and loudness. This runs on your computer. You can turn it off in Settings, Editing. The work waits while a film is exported and while playback drops pictures, and goes on afterwards. Work that you start yourself does not wait.

- **Light copies** are small copies for smooth playback of heavy files. When a file is too heavy to play, or its full pictures lie far apart, the app makes one by itself in the background. You can also right-click a file and choose "Make light copies", or type the same words in the field for all footage. The finished film always uses the original. Light copies take up to 20 GB. Above that the ones that were not used for the longest time go first, never one of the open film.
- **Missing files.** When a film is opened and files are not where they were, a message says how many and has "Look in a folder". The same command is in the field: type "missing". A dot marks each file and its clips. For a single file select it and choose "Find the file again". Other missing files in that folder are found too. The check in Export names what is missing.
- **Search** looks at names, tags, and at what is said, when the speech has been written down.

## Editing

Titles and pictures are above, sound below. A higher picture track covers a lower one.

| To do this | Do that |
|---|---|
| Put a file where the playhead is and push the rest | , (insert) |
| Put it there and replace what is there | . (overwrite) |
| Cut | Ctrl+B at the playhead, or C for the blade |
| Delete and leave a gap | Del |
| Delete and close the gap | Shift+Del |
| Move | Drag. Hold Ctrl to turn snapping off for a moment, Alt to copy |

**Trimming.** The smart trim tool (T) picks the kind of trim from the place where you grab a clip:

- *Ripple*: near the end of one clip. The clip gets longer or shorter and everything after it moves.
- *Roll*: on the cut between two clips. One gets longer, the other shorter. Nothing else moves.
- *Slip*: in the upper half of a clip. Another part of the source is shown, and the clip stays where it is.
- *Slide*: in the lower half. The clip moves between its neighbours, which make room.

Each has its own tool too. Numbers next to the pointer show how far you went.

**Linked clips.** Picture and sound of one file move together. Alt and click takes one of them.

**Groups** keep clips together while you move them. **Nesting** puts clips into a sequence of their own, which then behaves like one clip. Double-click opens it.

**Cameras.** Select files of the same event in Footage and choose "Make a camera clip". They are put in step by their sound or their timecode. The tool Cameras (Shift+C) shows all of them. While the film plays, the keys 1 to 9 cut to that camera. Alt+1 to Alt+9 change the camera of the part at the playhead.

**Markers** (M) take a name, a note and a colour. Chapter markers go into the exported file.

**Make from this.** The field "Do or find anything" also makes whole versions: "Make a first cut of the footage", "Find the best moments", and a tall, square or wide copy that follows the main thing in the picture. Each opens as a new sequence. The one you were in stays as it is.

**Undo** keeps the last 500 steps while the film is open. The list starts empty when you open the film again. Each step records who made it. Your undo takes back your own latest step and never a change of an AI. Those are undone in Since (Ctrl+Shift+H). The built-in AI and agents can take back only their own steps.

## Speed

Ctrl+R changes the speed of a clip: a percentage, and backwards. Shift+R holds the frame at the playhead. In Movement the speed can have keyframes, so a clip can run into a slow moment and out again.

Slow motion needs frames that do not exist. Choose with "New frames" how they are made: Repeated holds the nearest one, Blended mixes two, and Drawn follows the movement between them. Drawn looks best and takes longest. It can smear where things cross.

Sound keeps its pitch, unless you turn that off.

## Transitions and effects

Drag a transition from the list Effects (Ctrl+3) onto a cut, or select a cut and press Ctrl+T for the standard one. Drag its ends to change its length. When a clip has no spare frames behind the cut, the app says so and uses its last frame.

Drag an effect onto a clip, or select clips and press Enter on the effect. Space tries it in the picture first. The tool Effects (Shift+F4) shows the effects of a clip in a row and works through them from left to right. Drag a name to change the order. The switch next to the name turns one off. "Save these as a preset" keeps the row for other clips.

Ctrl+C on one clip and Ctrl+Alt+V on others pastes its settings. You choose which parts.

An **adjustment layer** is an empty clip on a higher track. Its effects change everything below it.

**Masks and tracking** (F11). A mask limits a clip or one effect to a part of the picture: a rectangle, an ellipse, a shape you draw, the subject or a face. It has a soft edge and can be turned inside out. "Track on" (Enter) lets it follow what is inside, "Track back" does the same towards the start. A curve shows how sure the track is in each frame. When the track is lost, the window says where. Move the mask there and track on.

**Green screen** is an effect. Pick the screen colour from the picture, then set tolerance until the background is gone, and softness until the hair is back.

**Graph.** For more than a row can do, "Turn the row into a graph" gives a clip steps with branches, mixes and mattes.

## Movement

Everything with a small diamond can be animated. Click the diamond to set a keyframe at the playhead. Change the value somewhere else and there is a second one.

![Movement: the layers of a title and their keyframes](images/motion.jpg)

The tool Movement (F8) shows the layers of a title at the left and the keyframes as rows or as curves. Drag the handles of a curve to change how a movement starts and ends, or choose a ready one at Arrives and Leaves. Ready moves for the whole clip are in the list Effects.

In the picture you can grab a clip to move, size and turn it. With the switch "Path" a line shows its way. Drag the points on it.

**A formula** calculates a value, for example `wiggle(2, 30)` for a trembling of 30 pixels two times a second, or `value + beat(120) * 10` for a push on every beat at 120 beats a minute. While a formula makes a value, its curve is not drawn, because its keyframes no longer show what happens. The list of functions is in `crates/vv-tools/docs/expressions.md`.

**Depth.** Turn on Depth in All settings to turn a clip around any axis. Add a camera and move it through the layers.

## Titles, words and captions

![Words: what is said in the film, line by line](images/captions.jpg)

Titles, shapes, counters, charts and particles are clips without a file. Add one from the list Titles (Ctrl+2), from the Library, or with Ctrl+Shift+T, then type its text at the right. The picture follows every letter. A double click on a title, in the picture or in the timeline, brings you back to its text. Letters, words or lines can come in one after the other with 20 animations.

**Words** (F3) shows what is said in the film. With "Cut the film", select words and press Shift+Del: they go from the film and the gap closes. Del cuts them and leaves the gap. With "Correct the text" you change only what is written. "Replace" there takes whole words and keeps their capitals.

**Captions** have a track of their own. Make them from speech (Ctrl+Alt+C), add them from a file (SRT, VTT, ASS), or type. The list Captions (Ctrl+5) has the styles. "Words light up as spoken" is a switch at the right. For a second language choose "Another language" at the right, or "Copy to translate into" in the menu of Words, and write each line next to its original.

Writing down speech needs a speech model. The app shows its size and source before it downloads it. After that it works without a connection.

The app finds out which language is spoken before it writes anything down. When no model on your computer knows that language, it writes nothing, says what it heard and names the model that can write it. In a file with several languages, each part is written in its own.

## Colour

The tool Colour (F6) has six parts: Wheels, Curves, By hue, One colour, Detail and Match. The clips before and after the selected one stand in a row above them. The list Looks (Ctrl+6) opens at the left, with looks from files (.cube).

Work from left to right: exposure and warmth, then contrast, then the look. The scope at the right shows what your eyes get used to: waveform for brightness, red, green and blue for balance, vectorscope for hue and saturation, histogram for clipping.

**Clips that should look alike.** Grade one, press Ctrl+C, click the next one in the row, then Ctrl+Alt+V and Enter.

*Match* brings a clip close to the colours of another one. *Before* (Shift+D) shows the picture without the grade. *Split* (Shift+W) shows both with a line that you can drag.

Films can be HDR (HLG or PQ, Rec. 2020). SDR clips in an HDR film, and the other way round, are converted.

## Sound

![Sound: the tracks, their levels and the loudness of the film](images/sound.jpg)

Each sound clip has a level line and handles for fades. The tool Sound (F7) has one row for each track with its level, M to mute, S for solo, its effects and its meter.

**A voice over music.** Select a clip of the voice and turn on "Duck music under it". "Clean speech" takes noise out of a voice. Then press Esc, choose a loudness target and press "Reach the target".

Useful effects are EQ, compressor, limiter, gate, de-esser, noise removal, voice clean-up, room echo, reverb, delay and pitch. "Room echo" lowers the tail of a room behind a voice: set Room to about how long the room rings, then raise Amount.

Loudness is shown in LUFS, for the film and as a curve over its length. The web wants about -14 LUFS, European television -23 LUFS. An export can bring the file to a target too, and the film stays as it is.

The Library (Ctrl+8) has sounds, music and ambience. All of it is free for any use, also in films that you sell. "Make music" composes a piece with a given mood and length. "Record a voice" (Ctrl+Shift+R) and "Read text aloud" are in the list Sound.

## Edits by the AI

The built-in AI takes plain words, such as "cut the silences and add captions" or "turn this footage into a two-minute documentary". Press Ctrl+K, write what it should do and press Enter. The last row of the list says what the AI gets before you send. While it works you see its steps at the right. P pauses it and Shift+H takes the part back. In a film with eight scenes or more it gets the scene at the playhead first, and a second row asks about the whole film. When it asks you something, Alt+Enter gives the first answer and Alt+Shift+Enter the second, wherever you are. If the question is not in sight, the first press shows it. For longer work press Shift+H first and choose the part, how often it asks and what it should do. Without a language model it uses built-in rules, which understand a limited set of requests and say so when they do not. With a model of your choice it understands more. Add one in Settings, Connections: Anthropic, any service or local program that speaks the OpenAI format, or Vouy. Then the text of your request and what the model asks about the film goes to that service. Your footage does not.

These run on your computer without a service. What they make is ordinary clips and effects that you can change:

- Cut silences and filler words
- Find shots in a long file and cut it
- Cut to the beat
- Another shape of the film, vertical or square, that follows the subject
- Remove the background
- Find the strongest moments
- Make a first cut from raw footage, with music, titles, transitions, sound design and a grade

## Connecting agents and services

**Agents can edit with you.** While the app is open, an agent such as Claude Code, Cursor or Codex can work in the same film through MCP. Settings, Connections lists the programs on this computer that can do it. "Set up" shows what would change in the settings file of that program and writes it after your yes. "Undo the change" takes it out again. You can also copy the lines and put them in yourself. The page says whether an agent is connected now. More in [mcp.md](mcp.md).

**An agent with a key of its own is known by its name.** An agent without one carries the words "not proven", because a name alone proves nothing. One that calls itself like your built-in AI is shown with "(outside)" after its name. When the program of an agent closes while it holds a part, the window says that it is not connected. Its part stays its own until you take it back. A key is shown once. When you take it away, the agent is cut off at once.

**An agent edits only what you give it.** Settings, Control says what it gets and how often it asks. The table there sets what is allowed, asked or never done, such as reading other files, replacing files or using a paid service, with rules for one agent and a budget. More in [control.md](control.md).

**Since shows what changed.** When a job is done, press "Look" or Ctrl+Shift+H. Up and Down go through the changes with a picture before and now, Enter keeps one, Shift+U undoes it, Shift+Q asks about it, Esc closes the list, and Shift+Space plays only what changed. "Undo all" is one step that you can take back. Below stand the versions of the film from before each hand-over.

**Services.** V-O-U-Y VIDEO can use video, picture and voice services with your own key, and tools of other MCP servers. Prices are set by the services and charged by them. A service is shown as connected only after it has answered a real request with your key. Keys are kept in the keyring of your system when there is one, else in a file that only you can read. They are never written into a film. Copied voices and lip sync need a recorded yes of the person. This version cannot record one yet, so the app does not send them. Stock voices work as before.

## Export

![Export: format, file, checks and queue](images/deliver.jpg)

Ctrl+E opens Export. It reads from left to right.

1. **Format**: for the web, for a phone, a master for further work, only the sound, a short loop, or for another editor. "All formats and your own" has the rest.
2. **File**: name, place, the whole film or the marked part, size, quality, captions and loudness. "More" has the frames a second and everything about the file.
3. **Checked before writing**: loudness, black frames, missing files, captions, and faults such as jumps in the picture. "Show" marks the places on the strip.
4. **Queue**: Enter writes the film now, Shift+Enter adds it to the queue. You can go on editing. An export uses the film as it was when you started it.

A film longer than 20 seconds is made in parts, and the parts are kept in the cache. When you export the film again after a small change, only the parts that look different are made. The sound is mixed anew each time. Exports that were not done when the app closed are in the queue as paused after the next start. "Go on" makes the rest.

An export with a missing file is not stopped. Look at the check first: it names the file and has "Find files".

Hardware encoders are used when you turn them on and the computer has them.

**Timelines** can go to other programs as FCPXML, Final Cut Pro 7 XML, EDL or OpenTimelineIO. The app lists what the other format cannot hold. At the command line, `vouy-video convert film.vvproj film.fcpxml --for resolve` writes the file the way one program reads it (`resolve`, `final_cut` or `premiere`).

## Films, copies and recovery

A film is one file that ends in `.vvproj`. It is readable JSON.

Work that is not saved is copied every few moments. After a crash or a power cut, the start page offers it. When you open a film that has a newer copy, the window asks which of the two you want. If the built-in AI was at work when the program closed, the window says so: nobody holds the film then, and you can ask again. A film that an agent made while the window was closed is offered on the start page too.

"Collect the files of the film" copies the film with all its footage into one folder, for an archive or another computer.

## When something does not work

- **Playback is not smooth.** The app makes light copies of heavy files by itself. Until one is ready, choose half or a quarter at "Picture quality" in the menu. The export is not changed by this.
- **A file cannot be imported.** Run `vouy-video probe <file>`. It says what is inside. DRM-protected files cannot be opened.
- **No sound.** Settings, Sound output shows the output that is used.
- **Anything else.** Run `vouy-video doctor`. It checks folders, encoders, models, the sound output and connections.

What is not finished is listed in [roadmap.md](roadmap.md).
