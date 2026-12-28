# Roadmap and known limits

This list is honest on purpose. Nothing here is hidden behind a button that does not work.

## Not finished

| What | State |
|---|---|
| macOS | The code and the build job are there. Nobody has started the app on a Mac yet. |
| Windows | There is an installer and a portable zip. They were installed and started under Wine on Linux, where the window opens and draws a film. Wine lacks a few parts of Windows that the window needs, so stand-ins were used for them there. Nobody has started them on a real Windows computer. They are not signed. |
| OAuth for the built-in MCP server | It uses one secret token on this computer. Other servers that need OAuth can be connected. |
| AAF and OMF | Not planned for now. Use FCPXML, Final Cut Pro 7 XML, EDL or OTIO. |
| Plug-ins (OFX, VST3, AU) | None. Effects can be combined in the node graph. |
| RAW video | ProRes RAW and some camera formats that FFmpeg can read. No BRAW and no REDCODE settings. |
| HEVC and AV1 export | Only with an encoder of the graphics card or the system. |
| GPU rendering | The picture is calculated on the processor. That gives the same result on every computer, and is slower than a good graphics card for large formats and many layers. |
| Working in one project with several people | Not built. |
| Dubbing with moving lips, taking an object out of a shot, eye contact | Not built. Voices, pictures and clips can come from a connected service. |
| Finding footage by what the picture shows, in any words | Not built. Search goes by names, tags, looks and spoken words. |
| Recording the screen, sending films to YouTube or TikTok | Not built. The app writes the title, description, chapters and cover for you to copy. |
| Paid services such as fal, Higgsfield, ElevenLabs and Fish Audio | Built from their own documents and tried only against a stand-in on this computer, never with a real account. |

## Limits worth knowing

**Picture**

- Removing a background without a green screen takes more than a second of processor time per HD picture. The preview shows it as soon as it is ready, and the export waits for it. It works well for people and animals that stand out, and badly when clothes have the colour of the wall.
- Tracking follows points, planes and faces. It is not a full camera solver.
- Optical flow can smear where things cross.
- The key for green screens was only tried on made-up pictures, not on filmed ones.
- HDR was checked with numbers and converted pictures. Nobody has looked at it on an HDR screen. HDR films are written as VP9 or H.264 with 10 bits, not as HEVC, so some televisions do not play them from a file.
- Dolby Vision profile 5 is not read. Transparency in HEIC pictures is ignored.
- An export in 1080p took up to 2.5 GB of memory on a computer with 16 GB, and does not take more as the film gets longer ([numbers](benchmarks.md#a-film-of-90-minutes)). 4K takes more.
- A film longer than 20 seconds is exported in parts that are kept, so an export that was stopped or cut off makes only the rest. GIF, rows of pictures, films with an average bit rate and encoders of a graphics card are written in one piece and begin again. The sound is mixed anew each time, and grain or a moving look over the whole film makes all parts new when a cut near the start changes.
- Films with full pictures far apart answer slowly when you jump in them, until their light copy is ready.
- An export has a memory of its own for pictures, so editing during an export can use more memory than before.
- When a file of the film could not be read during an export, agents get a note that names it, but the export list in the window does not show it yet.

**Sound and speech**

- Transcripts need a speech model that is downloaded once. 16 languages were measured with sentences read aloud ([numbers](speech.md)), free talk, noise and music under speech were not.
- The small model for 99 languages is poor in Arabic, Dutch and Turkish and of little use in Persian, Hebrew, Hindi and Urdu. The large one still gets 24 to 42 of 100 words wrong in the last four.
- The built-in finder of languages mostly takes Urdu for Hindi and is often unsure of short pieces in Persian and Hebrew. Naming the language helps.
- Chinese comes with simplified and traditional characters mixed.
- Speakers are not told apart. [What that would need](speech.md#telling-speakers-apart).
- When the sound output stops taking sound, the film goes on with the next one after two seconds. This was tested with a stand-in, not by pulling a plug.
- Nobody has judged the narration voices by ear yet. A speech model understood 92 to 99 of 100 words, depending on the voice.
- From camera files with several mono tracks only the best one is read.
- Room echo lowers the tail of a room behind a voice and does not take all of it away. It was measured with rooms made by our own reverb. Nobody has listened to it on a recording from a real room yet.
- The music maker offers mood, length, tempo, key and a curve of energy, but no choice of instruments.
- A loudness target is met on the mix, before it is encoded. AAC, MP3 and Opus drop some treble, so films full of noise can come out up to 1.6 LU too quiet, with peaks slightly over full scale.
- A film at or below -69 LUFS counts as silent. A loudness target then changes nothing, and no note says so.
- When a loudness target cannot be reached, agents get a note, but the export list in the window does not show it yet.
- The limiter measures peaks between the samples with four times the sample rate. On very bright noise a finer meter can find peaks up to 0.7 dB above the ceiling.
- Drums with hardly anything between the hits cannot reach -14 LUFS, whatever the gain.
- Sound with 16 bits is written without dither. Use 24 bits for a master.

**Smart edits**

- The built-in rules for plain words understand a limited set of requests, in English. 533 are tested, and 8 of them still go wrong, such as "crossfade the clips" or "play the second half of the interview at 200%". Every plan is shown before anything changes. A connected language model understands more.
- The built-in rules make films by recipe: from footage, from words alone, and from a table. They only cut up the words they are given. Asked for a subject without words, they ask for them. Animated stories, replays, scoreboards, generated video and animated maps have no recipe, and the answer says so.
- The rules choose shots by the names and tags of the files, by movement, sharpness and faces, and by the words that are said. They do not look at a picture to know what it shows. Photos with names such as IMG_2041 are only placed by their look, and the plan says so.
- Two kinds of film are kept back and not offered: gaming, because the rules cannot tell a win from a loss, and sports, because they cannot tell a goal from a pause in the match. Asked for by name they are still made, and the plan begins with that warning.
- Wedding films show the names of the couple and use every photo before one comes back, but were tried only on photos and clips of other things. An interview with people in the picture was not tried again.
- Good on real footage and photos: travel, montage, documentary, trailer, vlog, music video, slideshow, narrated, explainer, tutorial, slides, moving type and audiogram. Passable: company, product, advert, property, news, social clip, event, lesson, data story, podcast and wedding.
- In a tall frame the middle of attention of a photo is a guess, so an animal can lose its head at the edge.
- A podcast film from sound alone shows photos with captions over the talk, or a moving wave when there are no photos. The photos need the words of the talk, so transcribe it first.
- The Assistant in the window does not find recipes of your own yet. Agents do.
- A statement card is made of several text layers, so new words for its clip change only the first. Maps on cards are places on a line.
- Charts read CSV files and pasted rows, not Excel files. A title that was added in the window cannot be drawn again for another shape yet.
- A storyboard gives a shot footage only when tags, the file name or spoken words name what the line describes. It cannot look at the picture, so most shots of a script stay empty cards.
- The tools for agents compose the music of a film when its plan is applied. The Assistant in the window still composes it while it plans, so a long film takes long to plan there.
- Finding cuts misses some in strobing light. Tags such as "water" or "night" can be wrong in dark shots.
- Reframing follows faces, people and movement. It does not see text, so a title inside the footage can be cropped. It does not know who speaks.

**Other programs and services**

- FCPXML is valid by Apple's own rules, and OpenTimelineIO's readers agree with our files in most cases. No file has been opened in Final Cut Pro, Premiere Pro or DaVinci Resolve yet, because none was available. What is written differently for DaVinci Resolve rests on what its users report.
- The start of a sound file is exact to the sample in FCPXML and OpenTimelineIO, and to the nearest frame in Final Cut Pro 7 XML and EDL.
- A recording whose timecode counts at another rate than its pictures, such as 25 on a film of 24, keeps its time but not always its numbers: OpenTimelineIO keeps both, FCPXML keeps the time, and Final Cut Pro 7 XML and EDL round to the nearest frame.
- In an EDL, recordings that run past midnight are written with 24:00:01:20 and not with 00:00:01:20.
- Masks, expressions, node graphs and most effects have no place in the exchange formats. The report after an export names what was left out.
- Copied voices, lip sync, and speech through fal, Replicate and ComfyUI are refused: they need a recorded yes of the person, and this version cannot record one yet.
- A provider's adapter is written after its public documentation and tested against a local stand-in. Adapters are marked in the app until somebody has used them with a real key.
- Encoding on graphics cards was only tested up to the point where it falls back to the processor. The computer that built this has none.
