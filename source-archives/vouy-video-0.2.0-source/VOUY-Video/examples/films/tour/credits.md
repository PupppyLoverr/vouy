# Credits for "From an empty project to a finished film"

A guided tour of V-O-U-Y VIDEO. The app in the picture is the real app, recorded on a private screen. The pointer, the rings, the key names and the "9 pictures" label are drawn in the film, at the places where the real pointer was.

## What the recordings show, and what they do not

- The app's clock stood still between two film frames, so computing time does not show. Nothing in the film says how fast the app is. Pictures are held while the voice speaks.
- The export is a time lapse: 90 seconds of work for 4 seconds of film, on a computer that was busy with other programs.
- Captions: a wait is cut out. Eight of the ten voice files had been written down before the recording.
- The assistant answered with its built-in rules. No language model was used.
- The other program that edits the open project is a small script that speaks MCP. Its steps were written beforehand.
- The projects were prepared by script.

## Pictures in the recordings

- Budgie Backgrounds, github.com/BuddiesOfBudgie/budgie-backgrounds, CC0 1.0. The waves are an artwork in woodblock style, the others are photographs. The collection does not name the maker of each picture.
- Map of the Earth by night: example image of three-globe 2.45.7, github.com/vasturiano/three-globe, MIT.
- Start page, poster of "Three facts about light": Big Buck Bunny, (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, CC BY 3.0.

## Voice, music, sound, type

- Voice: synthetic. Kokoro 82M, github.com/hexgrad/kokoro, Apache 2.0. Voice: Emma (bf_emma).
- Music: made by the music maker of V-O-U-Y VIDEO for this film.
- Mouse clicks: the built-in sound library, CC0 1.0.
- Type: Geist, SIL Open Font License 1.1.

## Make it again

`screen` is a folder with the recordings (start.mp4, drop.mp4 and so on, 19 files). `out` is an existing folder for the project and the film.

    vouy-video run examples/films/tour/film.json screen=/path/to/recordings out=/path/to/out

The Kokoro voice must be installed once: `vouy-video call model_install id=kokoro`.
