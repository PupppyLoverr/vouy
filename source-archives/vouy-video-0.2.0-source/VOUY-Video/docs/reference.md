# Reference

Everything the program offers by name. This file is written by `scripts/reference-docs.py`.

## Library

724 things, all free for any use. They are in the program and need no connection.

| Kind | Count | Groups |
|---|---|---|
| Sound | 410 | Interface (51), Notifications (28), Foley (20), Digital (20), Impact (17), Writing and drawing (16), Booms and bass (15), Keyboard (15), Logo stings (14), Texture (13), Risers and fallers (12), Impacts (12), Mechanical (12), Data (12), Whoosh (12), Ambience (12), Everyday props (10), Whooshes (9), Swishes and zips (9), Pops (9), Shimmers (9), Cinematic hits (8), Shape changes (8), Tones (8), Riser (8), Money (7), Swipes (6), Reverse whooshes (6), Appear and vanish (6), Time (6), Bounce spin zoom (5), Phone (5), Celebration (5), Drone (5) |
| Music | 35 | Cinematic (4), Emotional (4), Uplifting (4), Calm (4), Electronic (4), Tense (3), Lo-fi (3), Trailer (3), Corporate (3), Playful (3) |
| Title | 70 | Lower thirds (8), Titles (8), Numbers (6), Openers (5), Kinetic type (5), Social (5), Cinematic (4), Chapters (4), Headlines (4), Documentary (3), Quotes (3), Countdowns (3), End cards (3), News (3), Technical (3), Callouts (3) |
| Look | 52 | Retro (8), Bold (8), Film (7), Clean (6), Black and white (5), Warm (5), Cool (5), Soft (5), Cinema (3) |
| Lut | 32 | Cinema (4), Warm (4), Black and white (4), Soft (4), Retro (4), Film (4), Cool (3), Clean (3), Bold (2) |
| Motion | 51 | Camera (18), In (14), Loop (8), Out (7), 3D (4) |
| Transition | 60 | Movement (21), Shapes (14), Basic (8), Digital (6), Cinematic (5), Light (4), Audio (2) |
| Template | 14 | Film (3), Business (3), Social (3), Music (2), Travel (1), Memories (1), Education (1) |

## Effects

67. Every setting can be animated.

**Colour**

| Name | For scripts | What it does |
|---|---|---|
| Basic colour | `color` | Exposure, contrast, balance and saturation. |
| Colour wheels | `wheels` | Lift, gamma, gain and offset per channel. Each value is red, green, blue and master. |
| Curves | `curves` | Tone curves for all channels and for each. |
| By hue | `hue_curves` | Hue curves: shift hue, saturation or brightness by hue. |
| One colour | `qualifier` | Secondary correction: picks a colour range and changes only that. |
| From a file (.cube) | `lut` | A look from a .cube file (LUT) or a built-in one. |
| Tint | `tint` | Maps dark and light to two colours. |
| Black and white | `mono` | Mixes the channels to grey. |
| Invert | `invert` | Negative. |
| Posterise | `posterize` | Fewer tones. |
| Threshold | `threshold` | Two tones. |
| Colour match | `match` | Set by the matcher. Moves the look toward a reference. |
| Tone map | `tonemap` | Fits HDR into SDR. |

**Blur and sharpen**

| Name | For scripts | What it does |
|---|---|---|
| Blur | `gaussian_blur` | Smooth blur. |
| Motion blur | `directional_blur` | Blur along an angle. |
| Radial blur | `radial_blur` | Zoom or spin blur around a point. |
| Lens blur | `lens_blur` | Round highlights, like a wide aperture. |
| Tilt shift | `tilt_shift` | Sharp band, soft above and below. |
| Sharpen | `sharpen` | Unsharp mask. |

**Repair**

| Name | For scripts | What it does |
|---|---|---|
| Denoise | `denoise` | Cleans noise and keeps edges. |
| Stabilise | `stabilize` | Steadies a shaky shot. |
| Deflicker | `deflicker` | Evens out brightness over time. |
| Lens correction | `lens_correct` | Straightens a wide lens. |

**Light**

| Name | For scripts | What it does |
|---|---|---|
| Glow | `glow` | Light spreads from bright parts. |
| Light rays | `light_rays` | Shafts of light from a point. |
| Lens flare | `lens_flare` | A flare with ghosts and a streak. |
| Light leak | `light_leak` | Warm light drifts over the frame. |
| Vignette | `vignette` | Darkens the edges. |
| Fog | `fog` | Drifting mist. |
| Spotlight | `spotlight` | Lights one area and darkens the rest. |

**Stylise**

| Name | For scripts | What it does |
|---|---|---|
| Drop shadow | `drop_shadow` | A shadow behind the layer. |
| Outline | `outline` | A line around the layer. |
| Film grain | `film_grain` | Moving grain. |
| Old film | `old_film` | Dust, scratches, flicker and weave. |
| VHS | `vhs` | Tape noise, colour bleed and tracking errors. |
| CRT screen | `crt` | Curved glass, scan lines and glow. |
| Halftone | `halftone` | Printed dots. |
| Mosaic | `pixelate` | Large pixels. |
| Edges | `edges` | Draws only the outlines. |
| Cartoon | `cartoon` | Flat tones with ink lines. |
| Emboss | `emboss` | Raised relief. |
| Text art | `ascii` | Rebuilds the picture from characters. |
| Repeat | `repeat` | Tiles the layer. |
| Reflection | `reflection` | A fading mirror image below. |

**Distort**

| Name | For scripts | What it does |
|---|---|---|
| Glitch | `glitch` | Broken blocks and split colours. |
| Colour split | `chromatic` | Red and blue drift apart. |
| Wave | `wave` | Ripples across the layer. |
| Ripple | `ripple` | Rings from a point. |
| Turbulence | `turbulence` | Organic warping. |
| Heat haze | `heat_haze` | Rising hot air. |
| Bulge | `bulge` | Pushes out or pinches in. |
| Twirl | `twirl` | Spins the middle. |
| Fisheye | `fisheye` | A wide lens. |
| Globe | `globe` | Wraps a flat world map, or any picture, around a lit ball. |
| Kaleidoscope | `kaleidoscope` | Mirrored wedges. |
| Mirror | `mirror` | Reflects one half. |
| Corner pin | `corner_pin` | Places the four corners. Used by the planar tracker. |
| Camera shake | `shake` | Handheld movement. |
| Beat zoom | `punch_zoom` | Zooms in on every beat. |

**Key and matte**

| Name | For scripts | What it does |
|---|---|---|
| Green screen | `chroma_key` | Removes a colour and cleans the spill. |
| Luma key | `luma_key` | Removes dark or bright parts. |
| Difference key | `difference_key` | Removes what matches a clean plate. |
| Remove background | `remove_background` | Keeps the subject. Uses the local model when it is installed, and motion and colour when it is not. |
| Matte choke | `matte_choke` | Shrinks, grows or softens the edge. |

**Time**

| Name | For scripts | What it does |
|---|---|---|
| Echo | `echo` | Trails of earlier frames. |
| Strobe | `strobe` | Flashes or skips frames. |
| Lower frame rate | `posterize_time` | Holds frames for a stepped look. |

## Transitions

40. Between two clips, or at the start or end of one.

**Basic**

| Name | For scripts | What it does |
|---|---|---|
| Cross dissolve | `cross_dissolve` | One picture fades into the next. |
| Dip to colour | `dip_to_color` | Through a colour. |
| Additive dissolve | `additive_dissolve` | A bright, filmic dissolve. |
| Blur dissolve | `blur_dissolve` | Both sides blur as they cross. |
| Luma fade | `luma_fade` | Bright parts change first. |

**Movement**

| Name | For scripts | What it does |
|---|---|---|
| Push | `push` | The new picture pushes the old one out. |
| Slide | `slide` | The new picture slides over. |
| Whip pan | `whip` | A fast pan with motion blur. |
| Zoom in | `zoom_in` | Punches through into the next shot. |
| Zoom out | `zoom_out` | Pulls back into the next shot. |
| Spin | `spin` | Rotates through the cut. |
| Roll | `roll` | A tumbling camera roll. |
| Cube | `cube` | Two faces of a turning cube. |
| Flip | `flip` | Turns over like a card. |
| Fold | `fold` | Folds away in strips. |
| Page curl | `page_curl` | Peels like paper. |
| Elastic push | `elastic` | Pushes and settles with a bounce. |
| Shake cut | `shake_cut` | A hard cut with an impact shake. |

**Shapes**

| Name | For scripts | What it does |
|---|---|---|
| Wipe | `wipe` | A straight edge crosses the frame. |
| Circle | `circle` | Opens or closes as a circle. |
| Diamond | `diamond` | Opens as a diamond. |
| Clock | `clock` | Sweeps around the centre. |
| Blinds | `blinds` | Strips open together. |
| Checkerboard | `checker` | Squares change in turn. |
| Split | `split` | Doors open from the middle. |
| Colour blocks | `shape_blocks` | Bars of colour sweep across. |

**Cinematic**

| Name | For scripts | What it does |
|---|---|---|
| Ink | `ink` | Spreads like ink in water. |
| Film burn | `burn` | Burns through with an orange edge. |
| Rack focus | `defocus` | Loses focus and finds the next shot. |
| Ripple | `ripple` | A water ring carries the change. |
| Flow morph | `morph` | Bends one picture into the next. Good for jump cuts. |

**Light**

| Name | For scripts | What it does |
|---|---|---|
| Light leak | `light_leak` | Warm light washes over the cut. |
| Flash | `flash` | A camera flash. |
| Flare sweep | `lens_flare` | A flare crosses as the picture changes. |

**Digital**

| Name | For scripts | What it does |
|---|---|---|
| Glitch | `glitch` | Breaks up and resolves. |
| Pixelate | `pixelate` | Dissolves into large pixels. |
| Colour split | `rgb_split` | Channels separate through the cut. |
| Static | `static` | Television noise. |
| Smear | `data_mosh` | Drags the old picture along its movement. |

**Audio**

| Name | For scripts | What it does |
|---|---|---|
| Audio crossfade | `crossfade` | Equal power. For audio tracks. |

## Generators

20. Clips without a file.

**Text**

| Name | For scripts | What it does |
|---|---|---|
| Title | `title` | Styled text with animation by letter, word or line. |
| Counter | `counter` | A number that counts. Animate progress from 0 to 1. |
| Caption | `caption` | Subtitle text with optional word highlighting. |

**Backgrounds**

| Name | For scripts | What it does |
|---|---|---|
| Solid | `solid` | One colour. |
| Gradient | `gradient` | A blend of up to three colours. |
| Flowing gradient | `mesh` | Soft colours that drift. |
| Fractal noise | `noise` | Clouds, smoke and texture. |
| Grid | `grid` | Lines or dots, flat or in perspective. |
| Starfield | `starfield` | Stars that rush past or hang still. |

**Shapes**

| Name | For scripts | What it does |
|---|---|---|
| Rectangle | `rectangle` | A box with round corners. |
| Ellipse | `ellipse` | A circle or oval. |
| Polygon | `polygon` | A polygon or star. |
| Line | `line` | A line or arrow that can draw itself. |
| Path | `path` | A shape from an SVG path. |
| Speed lines | `rays` | Lines that burst from a point. |

**Particles**

| Name | For scripts | What it does |
|---|---|---|
| Particles | `particles` | Thousands of sprites with forces. |

**Data and devices**

| Name | For scripts | What it does |
|---|---|---|
| Chart | `chart` | Bars, lines or a ring from a list of numbers. |
| Progress | `progress` | A bar or ring that fills. |
| Audio visual | `waveform` | Moves with the sound under it. |
| Device frame | `frame` | A window, phone or browser around a clip below. |

## Sound effects

19. For clips, tracks and the whole mix.

**Tone**

| Name | For scripts | What it does |
|---|---|---|
| Equaliser | `eq` | Low cut, low shelf, two bells, high shelf and high cut. |
| Pitch | `pitch` | Higher or lower without changing the length. |
| Saturation | `distortion` | Warm drive to heavy distortion. |
| Telephone | `telephone` | A narrow phone or radio sound. |

**Dynamics**

| Name | For scripts | What it does |
|---|---|---|
| Compressor | `compressor` | Evens out loud and quiet. |
| Multiband | `multiband` | Three bands of compression for mastering. |
| Limiter | `limiter` | Never louder than the ceiling. True peak. |
| Loudness | `loudness` | Set by the mastering tool to reach a target. |
| Gate | `gate` | Silence below a level. |
| Ducking | `ducking` | Lowers this sound while another track is talking. |

**Clean-up**

| Name | For scripts | What it does |
|---|---|---|
| De-esser | `deesser` | Softens sharp s sounds. |
| Noise reduction | `noise_reduction` | Learns steady noise and removes it. |
| De-hum | `dehum` | Removes mains hum and its harmonics. |
| Room echo | `dereverb` | Lowers the tail a room leaves behind a voice. |
| Voice enhance | `voice` | Clean, level and present speech in one step. |

**Space and movement**

| Name | For scripts | What it does |
|---|---|---|
| Reverb | `reverb` | A room, hall or plate. |
| Delay | `delay` | Echoes. |
| Chorus | `chorus` | Thickens with small delays. |
| Stereo width | `stereo_width` | Narrower or wider. |
