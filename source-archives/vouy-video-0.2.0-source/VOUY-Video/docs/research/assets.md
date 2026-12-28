# Licensed assets and small models

Collected 2026-12-23 from inside the build sandbox. This is a licence reading by a researcher. It is not legal advice.

How to read the claims:

- **Verified**: the licence file, README or package was opened here, or the model graph was loaded here.
- **Search only**: read in a web search result. The page itself could not be opened.
- **Unverified**: no source confirmed it.

Paths below that start with `S` were in a temporary folder of the research. It no longer exists.

## 1. Decisions for the product

1. Bundle the Wyzowl SFX Kit as the built-in sound library. It has 320 sounds, it is CC0, and it carries sync points and usage notes that an agent can read. The FLAC files take 27 MB, which is too much for a 50 MB app. The total length is only 309.6 s. At 96 kbit/s that is about 3.7 MB by calculation. No encode was run.
2. Bundle these models: Silero VAD (1.25 MB), UltraFace slim or RFB (1.2 to 1.3 MB), YuNet (0.23 MB), GTCRN (0.54 MB), u2netp (4.6 MB). About 8 MB in all. This does not count the inference runtime.
3. Download on first use: Whisper tiny.en int8 (103 MB) and any voice.
4. Do not offer the Piper `lessac` voice as a default, nor `libritts_r`. See section 5. Use `ljspeech`, Kokoro or KittenTTS.
5. Never ship files from Mixkit, Pixabay, Pexels, Zapsplat, Soundsnap or Boombox inside the app. Let the user connect or import them.

## 2. "Soundcuts" and sound libraries

### Soundcuts

No sound library called "Soundcuts" was found.

- npm has no `soundcuts` or `sound-cuts` package. Verified.
- One web result matches the name: https://www.soundcuts.net/, the site of Soundcuts Ltd, a studio that does sound design, music and speech production. Search only. The host is blocked here. No downloadable library or licence was seen.
- The nearest name is **soundcn** (https://github.com/kapishdima/soundcn), a registry of 700+ interface sounds. It may be what the brief meant. That is a guess. Ask the user.

If Soundcuts is a product the user has seen, we need its URL and licence page before we use anything from it.

### soundcn: read this before use

- The repo README says most sounds are CC0, mainly from Kenney. It also says a **World of Warcraft collection of 110 sounds is property of Blizzard Entertainment and is not free**. Verified.
- Do not import the whole registry.
- The npm package `soundcn@0.1.0` tags its entries `license: "CC0"`, `author: "Kenney"` (703 entries by count of the tags). A search for Blizzard or Warcraft in that package found nothing. Verified. Prefer the npm package, or take the sounds from Kenney directly.

### May be redistributed inside the app

| Library | What it is | Licence | Status | Get it |
|---|---|---|---|---|
| **Wyzowl SFX Kit** | 320 sounds in 28 categories: whooshes, impacts, risers, pops, interface, keyboard, logo stings, foley, data, money, notifications | CC0 1.0. README: "Free for any use, commercial or not", no credit | Verified in https://github.com/wyzowl/sfx-kit LICENSE and README | `npm pack @fastmotion/sfx` (0.7.0, FLAC, has `LICENSE-SOUNDS`) or `npm pack sfx-brain-kit` (1.0.1, WAV) |
| **uisfx** | 78 sound names, 936 files per format (ogg and mp3). That is 12 variants of each name | Audio CC0, code MIT | Verified, `LICENSE-AUDIO` | `npm pack uisfx` (0.4.0) |
| **plinkfx** | 274 game sounds as code (count from its npm description) | Sounds CC0, code MIT. The CC0 covers rendered audio | Verified, `LICENSE-SOUNDS` | `npm pack plinkfx` (0.3.0) |
| **Efface Royalty Free Music Pack** | 41 music tracks, 79 to 103 s, about 380 kbit/s mp3 | CC0 1.0 LICENSE file | Verified. The README has no other terms. The author's site was not checked | https://github.com/effacestudios/Royalty-Free-Music-Pack |
| **@pmndrs/assets** | HDRIs, matcaps, normals, textures, Inter font. Stored as base64 in JS modules | CC0 1.0. Fonts have their own licence | Package verified. Font note comes from the cc0-library catalogue | `npm pack @pmndrs/assets` (1.7.0) |

`S/sfx/wyzowl-sfx-kit/sounds.json` has these fields per sound: `id, name, category, file, duration, sync, level, rate, fitsSeconds, description, character, useFor, avoidFor, pairsWith, tags`. `sync` is the moment inside the file that should land on the visual hit. Start the clip at `visual time - sync`.

More CC0 audio repos on GitHub. The evidence is quoted from the cc0-library catalogue. The repos were not opened: lavenderdotpet/CC0-Public-Domain-Sounds, sgossner/VCSL, adafruit/Adafruit-Sound-Samples, facebookincubator/Meta-open-sound, subsoap/chip-sounds, PanderMusubi/sound-effects-library-weapons, MckAudio/MckSamplePacks, Yale-OMI/sample-pack-vol-1.

### May be used in a finished video, may not be shipped as files

| Source | Rule | Status |
|---|---|---|
| Mixkit | Own licence per item type, not CC0. A blog says sounds may not be redistributed on their own, as stock or in templates | Search only. mixkit.co is blocked here |
| Pixabay | Pixabay Content License since January 2019, not CC0. A blog says standalone redistribution is barred | Search only. pixabay.com is blocked here |
| Pexels | Not CC0. No selling or distributing "Standalone" content. No bulk copying. No scraping for machine learning | Search only |
| Zapsplat | Keeps copyright under its Standard License. CC0 items exist | Search only |
| Soundsnap | No copying for redistribution. No training of external AI models | Search only |
| MTMograph Boombox | May edit and sync with video. May not resell raw files or give them to third parties | Search only |
| Lots of Sounds | Sounds are CC0. The full catalogue and downloads need a paid account | README of `lotsofsounds@0.1.0`, verified. The CC0 grant lets us ship a sound we already hold. Bulk copying of the catalogue may break the site terms, which were not read |
| @remotion/sfx | MIT covers a list of URLs on remotion.media. The docs say to check the licence on each sound's page | Verified in the package and docs source. Do not treat the audio as MIT |

### Asset search over MCP

**cc0-library-mcp** (https://github.com/sanghyoLe/cc0-library, npm `cc0-library-mcp` 0.2.14, code MIT, catalogue CC0) is a good first entry for our MCP client. Verified from its README and package:

- Tools: `search_assets`, `get_asset`, `download_asset`, `list_sources`.
- 17 searchable sources and a catalogue of 681 CC0 sources with evidence.
- Each result says who declared the licence in `licenseEvidence.declaredBy`: `library`, `institution` or `uploader`. Treat `uploader` as weaker.
- Its exclusion list names Unsplash, Pixabay, Pexels, NASA, LibriVox, Coverr, Mixkit, Burst and Vecteezy as not CC0.
- Start command from its README: `npx -y cc0-library-mcp`. It needs Node 20 or later. It was not run here.

Our own library should copy the `licenseEvidence` idea: store licence, source URL, author, who declared it and the date with every asset.

### Motion assets

No clearly licensed Lottie or motion template pack was found on npm in the time available. Mantissa VJ loops (https://mantissa.xyz/vj.html) are listed as CC0 in the cc0-library catalogue. The site was not opened. Draw our own motion presets. They then carry our licence.

## 3. Video footage and stills

Full table with credits and frame descriptions: `S/footage/MANIFEST.md`. Contact sheets are next to it. Total 274 MB.

What is there:

- `clips/`: 15 clips with a known licence. Big Buck Bunny 1080p at 24 and 60 fps, 10 Intel clips, 1 SA-V clip, Sintel and Tears of Steel.
- `stills/`: 21 CC0 images at 3840 px wide or more, 4 CC0 Landsat pictures, 2 Earth maps.
- `review/`: 8 clips that look good but have no clear licence. Do not publish them.

Limits an editor should know:

- Real footage is thin. Only three real-world clips in `clips/` are 1080p: `intel-classroom`, `intel-worker-zone-detection`, `intel-bolt-multi-size-detection`. All are static shots.
- The talking-head clips are 768x432 at 12 fps. The people do not speak to camera. Use them for face tracking and matting tests.
- The strongest pictures are the 4K stills. Build the demo film from pan and zoom moves on stills, title design, CC0 music, and Blender film shots.
- The five SAM 2 gallery clips are the best looking real footage found. The repo gives no licence for them. The SA-V dataset README does say CC BY 4.0, but it does not name these files.
- Tears of Steel: a search result for the Blender copyright file says the soundtrack is CC BY-ND 3.0. Mute it.
- CC BY covers copyright. It does not prove a model release for the people shown.

Download URLs that worked, all with HTTP 200:

```
https://raw.githubusercontent.com/bower-media-samples/big-buck-bunny-1080p-60fps-30s/master/video.mp4
https://raw.githubusercontent.com/bower-media-samples/big-buck-bunny-1080p-30s/master/video.mp4
https://raw.githubusercontent.com/intel-iot-devkit/sample-videos/master/<name>.mp4
https://raw.githubusercontent.com/mdn/shared-assets/main/videos/sintel-short.mp4
https://raw.githubusercontent.com/mdn/shared-assets/main/videos/tears-of-steel-battle-clip-medium.mp4
https://raw.githubusercontent.com/facebookresearch/sam2/main/sav_dataset/example/sav_000001.mp4
https://raw.githubusercontent.com/BuddiesOfBudgie/budgie-backgrounds/main/backgrounds/<name>.jpg
https://raw.githubusercontent.com/leouieda/landsat-wallpapers/main/wallpapers/<name>.jpg
https://raw.githubusercontent.com/effacestudios/Royalty-Free-Music-Pack/master/<name, URL encoded>.mp3
```

Network notes: `github.com/<owner>/<repo>/raw/...` and `api.github.com` return 403 here. `raw.githubusercontent.com`, `media.githubusercontent.com` (for Git LFS files), release downloads and `git clone` work. huggingface.co, archive.org, openslr.org and upload.wikimedia.org are blocked, both for curl and for the fetch tool.

NASA media: a NASA page seen in search says its content is generally not subject to copyright in the United States. The insignia is protected, and use must not imply endorsement. It is not a CC0 grant. Search only.

### Music picks for a demo film

Folder `S/music/efface/`, 41 tracks, 171 MB, CC0. Loudness was measured with ffmpeg `ebur128`. Nobody listened to them, so pick by ear. A low LRA means a steady level, which sits better under speech.

| Track | Length | Loudness | LRA |
|---|---|---|---|
| Happy Life | 90.9 s | -23.0 LUFS | 1.5 |
| The Mystery | 90.9 s | -16.1 LUFS | 1.6 |
| THE CLOWN | 91.9 s | -21.2 LUFS | 1.9 |
| breaker | 91.0 s | -23.5 LUFS | 2.0 |
| Science Fiction | 90.9 s | -18.8 LUFS | 2.5 |
| player | 91.0 s | -23.5 LUFS | 2.8 |
| Cinemato | 91.0 s | -23.8 LUFS | 3.8 |
| slow down | 101.7 s | -18.5 LUFS | 5.7 |
| The Champion | 91.0 s | -18.8 LUFS | 8.2 |
| Worship Me | 101.7 s | -13.8 LUFS | 13.6 |

## 4. ONNX models

Folder `S/models/`. Every file below was opened with the Python `onnx` package. Kokoro and KittenTTS fail the strict `onnx.checker` test because their nodes are not in topological order. They still parse. They were not run in ONNX Runtime here, so test them first.

`?` or a name means a dynamic dimension.

| File | Bytes | Licence | Inputs | Outputs |
|---|---|---|---|---|
| silero_vad_16k_op15.onnx | 1,250,932 | MIT | `input` f32 [batch, sequence]; `state` f32 [2, batch, 128]; `sr` i64 scalar | `output` f32 [batch, 1]; `stateN` f32 [2, batch, 128] |
| silero_vad.onnx | 2,204,103 | MIT | same names and types | same |
| silero_vad_v4_sherpa.onnx | 643,854 | MIT | `x` f32 [1, 512]; `h` f32 [2, 1, 64]; `c` f32 [2, 1, 64] | `prob` f32 [?, 1]; `new_h`; `new_c` |
| u2netp.onnx | 4,574,861 | U-2-Net is Apache-2.0, rembg is MIT | `input.1` f32 [1, 3, 320, 320] | seven maps `1959` to `1965`. Use the first, f32 [1, 1, 320, 320] |
| silueta.onnx | 44,173,029 | rembg is MIT. Weight licence unverified | `input.1` f32 [1, 3, 320, 320] | seven maps, use the first |
| ultraface-slim-320.onnx | 1,195,330 | MIT | `input` f32 [1, 3, 240, 320] | `scores` f32 [1, 4420, 2]; `boxes` f32 [1, 4420, 4] |
| ultraface-RFB-320.onnx | 1,270,727 | MIT | `input` f32 [1, 3, 240, 320] | `scores` [1, 4420, 2]; `boxes` [1, 4420, 4] |
| ultraface-RFB-640.onnx | 1,588,012 | MIT | `input` f32 [1, 3, 480, 640] | `scores` [1, 17640, 2]; `boxes` [1, 17640, 4] |
| yunet_2023mar.onnx | 232,589 | MIT | `input` f32 [1, 3, 640, 640] | `cls_8/16/32`, `obj_8/16/32`, `bbox_8/16/32` (4 values), `kps_8/16/32` (10 values). Rows 6400, 1600, 400 |
| gtcrn_simple.onnx (noise removal) | 535,638 | MIT | `mix` f32 [1, 257, 1, 2]; `conv_cache` [2, 1, 16, 16, 33]; `tra_cache` [2, 3, 1, 1, 16]; `inter_cache` [2, 1, 33, 16] | `enh` [1, 257, 1, 2] and three new caches |
| tiny.en-encoder.int8.onnx | 12,937,772 | Whisper MIT, export by sherpa-onnx (Apache-2.0) | `mel` f32 [n_audio, 80, T] | `n_layer_cross_k`, `n_layer_cross_v` f32 [4, n_audio, T, 384] |
| tiny.en-decoder.int8.onnx | 89,853,865 | same | `tokens` i64 [n_audio, n_tokens]; `in_n_layer_self_k_cache`, `in_n_layer_self_v_cache` f32 [4, n_audio, 448, 384]; `n_layer_cross_k`, `n_layer_cross_v`; `offset` i64 [1] | `logits` f32 [?, ?, 51864]; two updated self caches |
| kokoro-int8-en-v0_19/model.int8.onnx | 134,186,977 | Apache-2.0 LICENSE in the archive | `tokens` i64 [1, n]; `style` f32 [1, 256]; `speed` f32 [1] | `audio` f32 [n], 24 kHz, 11 voices |
| kitten-nano-en-v0_1-fp16/model.fp16.onnx | 23,848,586 | Apache-2.0 LICENSE in the archive | `input_ids` i64 [1, n]; `style` f32 [1, 256]; `speed` f32 [1] | `waveform` f32 [n]; `duration` i64. 24 kHz, 8 voices |
| en_US-ljspeech-medium.onnx (Piper, int8) | 19,349,795 | Dataset public domain, see section 5 | `input` i64 [batch, phonemes]; `input_lengths` i64 [batch]; `scales` f32 [3] | `output` f32 [batch, 1, 1, n], 22.05 kHz |
| en_US-libritts_r-medium.onnx (Piper, int8) | 22,454,042 | Problem, see section 5 | as above plus `sid` i64 [1] | as above, 904 speakers |
| en_US-lessac-medium.onnx (Piper, int8) | 18,579,713 | Problem, see section 5 | as ljspeech | as ljspeech |

GTCRN metadata: 16 kHz, FFT 512, hop 256, window `hann_sqrt`.
Whisper tiny.en metadata: 80 mels, 1500 audio context, 448 text context, 4 layers, state 384.

### Smoke tests that ran here

ONNX Runtime from PyPI, CPU, one thread, first call, on a busy 4-core machine. The timings are rough.

| Model | Input | Result |
|---|---|---|
| UltraFace RFB-320 | frame of `intel-head-pose-face-detection-female` | top score 0.995, 12 ms |
| UltraFace slim-320 | same | 0.783, 11 ms |
| UltraFace RFB-640 | same | 0.944, 59 ms |
| Silero VAD 16k | jfk.wav, 11 s | 343 chunks, 223 marked as speech, 73 ms in total |
| u2netp | coffee frame | mask from 0 to 1, 459 ms |
| silueta | same | 1780 ms |

Preprocessing that worked:

- **UltraFace**: RGB, resize to the input size, `(x - 127) / 128`, NCHW. Boxes are x1, y1, x2, y2 from 0 to 1. The face score is column 1. It still needs non-maximum suppression.
- **Silero**: 16 kHz mono float. Send 576 samples: the last 64 samples of the previous chunk, then 512 new ones. Carry `state` forward.
- **u2netp**: RGB, 320x320, divide by the image maximum, subtract mean 0.485, 0.456, 0.406, divide by 0.229, 0.224, 0.225. Mask quality was not judged by eye.

At 459 ms per frame, u2netp is too slow for live preview on one CPU thread. Plan it as a cached background job.

### Download URLs that worked

```
https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad_16k_op15.onnx
https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx
https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx
https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx
https://github.com/danielgatis/rembg/releases/download/v0.0.0/silueta.onnx
https://raw.githubusercontent.com/Linzaer/Ultra-Light-Fast-Generic-Face-Detector-1MB/master/models/onnx/version-slim-320.onnx
https://raw.githubusercontent.com/Linzaer/Ultra-Light-Fast-Generic-Face-Detector-1MB/master/models/onnx/version-RFB-320.onnx
https://raw.githubusercontent.com/Linzaer/Ultra-Light-Fast-Generic-Face-Detector-1MB/master/models/onnx/version-RFB-640.onnx
https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx
https://github.com/k2-fsa/sherpa-onnx/releases/download/speech-enhancement-models/gtcrn_simple.onnx
https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-tiny.en.tar.bz2                  (118,071,777 bytes)
https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-en-v0_19.tar.bz2                          (103,248,205)
https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kitten-nano-en-v0_1-fp16.tar.bz2                      (26,855,312)
https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-ljspeech-medium-int8.tar.bz2         (21,090,429)
https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-libritts_r-medium-int8.tar.bz2       (23,398,348)
https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-lessac-medium-int8.tar.bz2           (20,969,179)
```

`silero_vad_half.onnx` returned 404 on the `master` path. It is not included.

## 5. Voice licences

- **Piper lessac**: the model card points to the Blizzard 2013 Lessac licence. A search result for that licence says non-commercial use only. An AGPL app with no usage limits should not ship it.
- **Piper libritts_r**: the dataset is CC BY 4.0, but the model card says "Fine-tuned from English lessac medium". Whether the Lessac terms carry over is an open question. Avoid it.
- **Piper ljspeech**: the model card says the dataset is public domain and the voice was "Trained from scratch". This is the cleanest Piper voice of the three.
- **Kokoro v0.19 and KittenTTS nano**: Apache-2.0 licence files are in the archives. The training data was not reviewed.
- All the voice archives include `espeak-ng-data`. The espeak-ng repo licence is GPL version 3. That fits an AGPL-3.0-or-later app. We must keep the notice and offer the source.
- KittenTTS is the smallest Apache-2.0 option: 27 MB download, 24 kHz, 8 voices.

## 6. Speech samples

| File | Length | What | Licence |
|---|---|---|---|
| `S/models/speech/jfk.wav` | 11.0 s, 16 kHz mono | Clip of a John F. Kennedy speech. From https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/samples/jfk.wav | The repo README gives no licence for the audio. A US president's official speech is normally a US government work and public domain in the US. Unverified for this file |
| `S/models/x_whisper-tiny.en/sherpa-onnx-whisper-tiny.en/test_wavs/0.wav` | 6.6 s, 16 kHz | Read speech from a novel. Text in `trans.txt` | Looks like LibriSpeech. The archive does not say so. Unverified |
| `.../test_wavs/1.wav` | 16.7 s, 16 kHz | same | same |
| `.../test_wavs/8k.wav` | 4.8 s, 8 kHz | same. Good for resampling tests | same |

LibriSpeech is distributed under CC BY 4.0 and built from LibriVox recordings. This comes from general knowledge. openslr.org is blocked here, so it is unverified.

For a narrated demo film, make the voice with KittenTTS, Kokoro or Piper ljspeech. That avoids any question about recordings.

## 7. Attribution the app must carry

If the bundle in section 1 is used, `THIRD_PARTY_NOTICES` needs:

- Silero VAD, MIT, Copyright (c) 2020-present Silero Team
- Ultra-Light-Fast-Generic-Face-Detector-1MB, MIT, Copyright (c) 2019 linzai
- YuNet, MIT, Copyright (c) 2020 Shiqi Yu
- GTCRN, MIT, Copyright (c) 2024 Rong Xiaobin
- U-2-Net, Apache-2.0
- Whisper, MIT, Copyright (c) 2022 OpenAI, when downloaded
- sherpa-onnx exports, Apache-2.0, when downloaded
- espeak-ng data, GPL-3.0, when a voice is downloaded
- Wyzowl SFX Kit, CC0. Credit is optional. Give it anyway

CC BY 4.0 material (Intel, SA-V) and CC BY 3.0 material (Blender films) needs author, licence, link and a note of changes in every published demo. Do not put CC BY clips in the installer unless the notices file lists them.

## 8. Open questions

1. What did the user mean by "Soundcuts"? We need a URL.
2. Are the SAM 2 gallery clips covered by CC BY 4.0? Only Meta can say.
3. Can the network policy allow archive.org, commons.wikimedia.org and huggingface.co? That would open up CC0 nature and city footage.
4. The exact Mixkit, Pixabay and Pexels licence texts must be read in a browser before we write any in-app copy about them.

## Sources

- https://github.com/wyzowl/sfx-kit
- https://github.com/kapishdima/soundcn
- https://github.com/romainsimon/uisfx
- https://github.com/sanghyoLe/cc0-library
- https://github.com/effacestudios/Royalty-Free-Music-Pack
- https://github.com/intel-iot-devkit/sample-videos
- https://github.com/facebookresearch/sam2/blob/main/sav_dataset/README.md
- https://github.com/BuddiesOfBudgie/budgie-backgrounds
- https://github.com/leouieda/landsat-wallpapers
- https://github.com/snakers4/silero-vad
- https://github.com/xuebinqin/U-2-Net
- https://github.com/Linzaer/Ultra-Light-Fast-Generic-Face-Detector-1MB
- https://github.com/k2-fsa/sherpa-onnx/releases
- Search only: https://www.soundcuts.net/, https://durian.blender.org/about/, https://mango.blender.org/about, https://download.blender.org/demo/movies/ToS/copyright.txt, https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html, https://help.pexels.com/hc/pt-br/articles/900005880463, https://www.nasa.gov/nasa-brand-center/images-and-media/, https://www.soundsnap.com/licence, https://www.zapsplat.com/license-agreement, https://mtmograph.com/pages/sfx-library-license, https://swarmify.com/blog/free-sound-effects-websites/
