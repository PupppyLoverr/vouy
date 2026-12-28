# What is inside V-O-U-Y VIDEO

V-O-U-Y VIDEO is licensed under the GNU Affero General Public License, version 3 or later (`LICENSE.txt`). It contains the work of others under these licences. The full texts are in the same folder.

## Media libraries, linked into the program

| Name | Version | Licence | Used for |
|---|---|---|---|
| FFmpeg | 8.0 | GPL 3 or later, as built here | Reading and writing media files |
| x264 | c24e06c | GPL 2 or later | H.264 encoding |
| libvpx | 1.15.2 | BSD 3-Clause | VP8 and VP9 |
| dav1d | 1.5.1 | BSD 2-Clause | AV1 decoding |
| Opus | 1.5.2 | BSD 3-Clause | Opus sound |
| LAME | 1f5cc94 | LGPL 2 or later | MP3 encoding |
| nv-codec-headers | 13.0.19.0 | MIT | Talking to NVIDIA encoders |
| zlib | 1.3.1, Windows only | Zlib | Compression |
| MinGW-w64 runtime | Windows only | Zope Public License 2.1 and public domain | Start-up code of the program |

`scripts/build-ffmpeg.sh` downloads exactly these versions and builds them. That is the complete source of the libraries.

H.264, HEVC and AAC are covered by patents in some countries. V-O-U-Y VIDEO does not come with a patent licence.

## Fonts

All under the SIL Open Font License 1.1: Anton, Bebas Neue, Caveat, Geist, Geist Mono, Instrument Serif, Oswald, Playfair Display, Space Grotesk, Syne.

## Icons

Tabler Icons, MIT.

## Models that run on your computer

| Name | Licence | Used for |
|---|---|---|
| Silero VAD | MIT | Finding speech |
| Whisper tiny, cut down to its language finder | MIT | Finding which language is spoken |
| YuNet, from the OpenCV Zoo | MIT | Finding faces |
| U²-Net, small version | Apache 2.0 | Separating a subject from its background |
| GTCRN | MIT | Cleaning noisy speech |

The voice uses a list of how English words are said, made from the CMU Pronouncing Dictionary (BSD 2-Clause, Carnegie Mellon University).

Models for transcripts and voices are not inside the program. The app shows their name, source, licence and size, and downloads them only when you ask for it. These turn speech into text:

| Name | Licence | Used for |
|---|---|---|
| Whisper tiny.en, base.en, by OpenAI | MIT | Transcripts in English |
| Whisper base, by OpenAI | MIT | Transcripts in 99 languages |
| Whisper large-v3-turbo, by OpenAI | MIT | Transcripts in 99 languages, with fewer mistakes |

The files are those of the sherpa-onnx project (Apache 2.0).

## Sounds

From the Wyzowl SFX Kit, CC0 1.0. All other sounds and all music in the library are made by the program itself and belong to the public domain (CC0 1.0). You can use them in your films without a credit, also in films you sell.

## Pictures

The two photos in the previews of the effects panel come from Budgie Backgrounds, CC0 1.0.

## Rust libraries

`RUST-CRATES.txt` lists every library with its version, licence and text. All licences are permissive or, for three libraries, MPL 2.0.
