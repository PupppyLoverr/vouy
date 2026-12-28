# Speech in other languages

Measured on 24 December 2026. The computer: Intel Xeon at 2.10 GHz, 4 cores, no graphics card, Linux. Other jobs ran at the same time, so it is faster on a quiet computer.

The recordings are from the dev part of FLEURS by Google: sentences from Wikipedia, read aloud. They come from the public bucket `storage.googleapis.com/xtreme_translations/FLEURS102`. FLEURS is known to be under CC BY 4.0, but the page that says so could not be opened from the computer that measured. The recordings are not in this repository.

Free talk, noise, music under speech and phone recordings were not measured.

## Wrong words

The language was named. Wrong, missing and extra words count, and letters instead of words for Japanese and Chinese. Up to 20 recordings for Whisper Base and 5 to 15 for Whisper Turbo.

| Language | Whisper Base | Whisper Turbo |
| --- | --- | --- |
| Arabic | 48.8 % of 377 | 5.3 % of 190 |
| Chinese | 34.6 % of 760 letters | 6.8 % of 133 letters |
| Dutch | 38.3 % of 452 | 13.0 % of 100 |
| English | 9.4 % of 406 | 5.9 % of 187 |
| French | 25.2 % of 440 | 6.2 % of 243 |
| German | 22.0 % of 491 | 3.4 % of 264 |
| Hebrew | 69.8 % of 288 | 28.9 % of 211 |
| Hindi | 102.0 % of 445 | 41.7 % of 144 |
| Italian | 20.1 % of 458 | 2.8 % of 107 |
| Japanese | 26.0 % of 953 letters | 4.7 % of 255 letters |
| Persian | 88.8 % of 438 | 26.5 % of 374 |
| Portuguese | 17.6 % of 427 | 2.2 % of 89 |
| Russian | 23.3 % of 395 | 4.3 % of 93 |
| Spanish | 13.9 % of 488 | 4.2 % of 212 |
| Turkish | 35.1 % of 336 | 8.6 % of 58 |
| Urdu | 62.6 % of 473 | 24.4 % of 119 |

The models for English only: Whisper Tiny 12.1 % and Whisper Base 7.9 % of 406 words.

Whisper Base writes Hindi mostly in Latin letters. In Persian, Hebrew, Hindi and Urdu it gets most words wrong, so there it is only used when you name the language. Part of the mistakes in Chinese are traditional characters where the text has simplified ones.

## Which language it is

30 recordings each, cut to 3, 5 and 10 seconds where they are long enough. A small model inside the program does this.

| Language | 3 seconds | 5 seconds | 10 seconds |
| --- | --- | --- | --- |
| Arabic | 27 of 30 | 30 of 30 | 15 of 15 |
| Chinese | 30 of 30 | 28 of 28 | 14 of 14 |
| Dutch | 20 of 30 | 23 of 28 | 10 of 12 |
| English | 30 of 30 | 27 of 27 | 8 of 8 |
| French | 30 of 30 | 27 of 27 | 12 of 12 |
| German | 22 of 30 | 26 of 29 | 19 of 20 |
| Hebrew | 21 of 30 | 19 of 25 | 6 of 10 |
| Hindi | 16 of 30 | 22 of 29 | 13 of 17 |
| Italian | 26 of 30 | 29 of 30 | 23 of 23 |
| Japanese | 27 of 30 | 29 of 30 | 18 of 18 |
| Persian | 16 of 30 | 21 of 30 | 23 of 25 |
| Portuguese | 27 of 30 | 30 of 30 | 19 of 19 |
| Russian | 30 of 30 | 28 of 30 | 19 of 19 |
| Spanish | 30 of 30 | 30 of 30 | 19 of 19 |
| Turkish | 29 of 30 | 29 of 29 | 21 of 21 |
| Urdu | 4 of 30 | 3 of 28 | 3 of 13 |
| All | 80.2 % | 87.2 % | 91.3 % |

Urdu is mostly heard as Hindi. Other speech was taken for English in 2 of 450 pieces of 3 seconds and in none of the longer ones. A piece takes 0.2 seconds. In 20 files joined from two languages, 98.5 % of 1432 seconds were given to the right language.

## Names

A list of names can be given with the sound. Whisper Base, with a list for each of 8 languages: Arabic, Dutch, English, French, German, Italian, Spanish and Turkish.

| What | Without a list | With the list | With a list of other names |
| --- | --- | --- | --- |
| Names spelled right, of 175 | 32 | 130 | not counted |
| Wrong words where names are spoken, of 2571 | 874 | 757 | 878 |
| Wrong words in other recordings, of 1328 | 305 | 306 | 303 |

A list makes the writing take up to about twice as long, because each piece is written twice.

## Speed and memory

One English recording of 67 seconds, while other jobs ran.

| Model | Processor time for a second of sound | Speed |
| --- | --- | --- |
| Whisper Tiny (English) | 0.10 s | 8.0 times real time |
| Whisper Base (English) | 0.16 s | 4.6 times real time |
| Whisper Base (99 languages) | 0.20 s | 4.0 times real time |
| Whisper Turbo (99 languages) | 0.87 s | 0.8 times real time |

Whisper Turbo needs 2.1 GB of memory while it works, Whisper Base 0.5 GB. It is given back afterwards.

## Measuring again

Put 16 kHz recordings with 16-bit samples in one folder for each language code, with a file `texts.tsv` (file name, tab, what is said). Then:

```bash
VOUY_MODELS=<models> VOUY_VOICES=<recordings> VOUY_MODEL=whisper-base cargo test -p vv-ai --test languages counts_wrong_words -- --nocapture
```

The other tests in that file measure the rest.

## Telling speakers apart

Not built. This is what it would need:

- A model that marks where one voice ends and another begins: pyannote segmentation 3.0, MIT (CNRS), 6.0 MB, or 1.5 MB in its small form. It took 104 ms for 10 seconds of sound and tells up to three voices apart in that time, two of them at once.
- A model that gives each voice a print to compare. One is WeSpeaker ResNet34-LM: 26.5 MB, 146 ms for 3 seconds. Its code is under Apache 2.0, and its documents say that the models follow the licence of the recordings they learned from (VoxCeleb, CC BY 4.0). Another is 3D-Speaker CAM++: 28.3 MB, 93 ms for 3 seconds, from a repository under Apache 2.0. Its model card could not be read. The licence of either has to be settled first.
- Our own code that groups the prints. It needs no model.
- A check that our runtime runs the first model. The times above were taken with another one.
- Recordings with known speakers to measure mistakes, such as AMI or VoxConverse.

Words already have a field for the speaker, and captions already break where it changes. Expect about 35 MB more and roughly 5 seconds for a minute of talk.
