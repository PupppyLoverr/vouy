# Credits for "Launch"

The film shows V-O-U-Y VIDEO in its own window. The windows are recordings of the real program. The pointer is drawn again on top, from the recorded movements. Some recordings run faster or slower than they were made, and waiting times are cut out, so the film does not show how fast the program is. The assistant in the film answers with its built-in rules, without an AI model. The agent in the film is a test program that calls the editor over MCP.

## Photographs

- Budgie Backgrounds, github.com/BuddiesOfBudgie/budgie-backgrounds, CC0 1.0. Used at full size: extreme desert hike. The recordings show projects made with more pictures of the same collection.

## Other films

Short pieces of these films are shown, without their sound. Their own credits stand beside them.

- Eight Minutes: Budgie Backgrounds, CC0 1.0. Landsat Wallpapers by Leonardo Uieda, CC0 1.0. Maps of the Earth: example images of three-globe, github.com/vasturiano/three-globe, MIT.
- Don't blink: Big Buck Bunny, (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, CC BY 3.0. Sintel and Tears of Steel, (c) Blender Foundation, CC BY 3.0. Sample videos by Intel IoT DevKit, github.com/intel-iot-devkit/sample-videos, CC BY 4.0. Edited. Photographs from Budgie Backgrounds, CC0 1.0.
- Type and shape: only shapes and type made in V-O-U-Y VIDEO.

## Voice

- Synthetic. Kokoro 82M, github.com/hexgrad/kokoro, Apache 2.0. Voice: George (bm_george).

## Music and sound

- Music: composed by the music maker of V-O-U-Y VIDEO for this film (electronic, 120 beats a minute, seed 9).
- Sounds: the built-in sound library of V-O-U-Y VIDEO, partly synthetic, partly from sfx-kit by Wyzowl, github.com/wyzowl/sfx-kit, CC0 1.0.

## Type

- Geist, SIL Open Font License 1.1.

## Files beside the script

- window-dune.jpg: a frame of a recording of the program.
- window-launch.jpg: the program with the project of this film open in it.

## Make it again

`screen` is the folder with the recordings, `stills` the folder with the photographs, `films` a folder with eight-minutes/eight-minutes.mp4, hard-cuts/hard-cuts.mp4 and type-and-shape/type-and-shape.mp4, and `out` an existing folder for the project and the film.

    vouy-video run examples/films/launch/film.json screen=/path/to/screen stills=/path/to/stills films=/path/to/films out=/path/to/out

The Kokoro voice must be installed once: `vouy-video call model_install id=kokoro`. The film names the size of the program. Give `size="83 MB"` with the true number when it changes.
