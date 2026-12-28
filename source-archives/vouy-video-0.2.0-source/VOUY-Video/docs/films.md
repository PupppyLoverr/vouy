# Demo films

Every film here was cut, animated, mixed and rendered with V-O-U-Y VIDEO. Each one in this first list is a script of tool calls, the same calls an agent makes over MCP. Running a script gives the finished film and an ordinary project that you can open and change.

| Film | Length | What it shows | Script |
|---|---|---|---|
| Eight Minutes | 5:02 | A documentary about light, made from still pictures and generators: layers in depth, cameras, masks, planets, a spoken text, eight cues of music, captions | [eight-minutes](../examples/films/eight-minutes) |
| Don't blink | 1:04 | A reel of hard cuts on the beat: whips, speed curves, freeze frames, panels, a portal zoom, sound on every cut | [hard-cuts](../examples/films/hard-cuts) |
| Type and shape | 0:48 | Motion graphics without any footage: one line turns into a square, a cube, a city, a chart and a voice | [type-and-shape](../examples/films/type-and-shape) |
| Three facts about light | 0:28 | A vertical clip for phones, reframed from wide footage, with captions by word | [vertical](../examples/films/vertical) |
| Launch | 1:26 | What the program is, in its own window | [launch](../examples/films/launch) |
| Tour | 3:02 | From an empty project to a finished file, step by step, recorded in the real app | [tour](../examples/films/tour) |

The rendered files are too large for the repository. The scripts make them again. The launch film was rendered in four parts side by side to save time, and joined without encoding it again.

**Don't blink flashes fast in red and white, most of all near the end.** It was not tested for people who are sensitive to flashing light.

## Films of version 0.2.0

Made with the editor through its MCP server by an agent that wrote the calls. Their scripts are not in the repository yet.

| Film | Length | What it shows |
|---|---|---|
| Launch | 0:54 | The program in one sitting: edit by hand, ask for a cut, take the film back, colour, sound, captions, other shapes. The window is the real program. The cuts of the agent were a script, not a language model |
| It cuts. You check. | 0:28 | A teaser, wide and vertical |
| How old is sunlight? | 0:42 | Numbers and charts, without footage |
| Why is the sky blue? | 1:16 | An explainer, drawn by the program and spoken by its own voice |
| Advert | 0:20 | One set of pictures as a wide, a square and a vertical film with another text |
| Everything rhymes | 0:35 | A hard edit: 3D moves, cuts on shapes, sound on every cut. It flashes fast |

The photographs are by Budgie Backgrounds (CC0 1.0), and two satellite pictures in Everything rhymes are Landsat Wallpapers by Leonardo Uieda (CC0 1.0). Its music is Fury by Efface Studios (CC0 1.0). Nothing in these films is moving footage: the movement is made by the editor. Nobody has judged their sound by ear yet, only by measurement.

## Make one yourself

```bash
vouy-video run examples/films/type-and-shape/film.json out=films
```

`out` is a folder that exists. The other films also need their footage: the text at the start of each script names the folders, and `credits.md` next to it lists every source with its licence and its address.

Films with a voice need it once:

```bash
vouy-video call model_install id=kokoro
```

To look inside instead of only watching, open the `.vvproj` file that the script writes.

## Sources

Only material with a licence that allows this use is in the films: CC0, CC BY, MIT, public domain, or made by the program. The credits of each film are in its folder.

The voices are synthetic. The picture of the Sun, the planets seen from space and the weather in Eight Minutes are drawings by the program, not observations.
