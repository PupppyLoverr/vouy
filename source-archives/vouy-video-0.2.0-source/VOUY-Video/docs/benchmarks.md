# Benchmarks

Measured with `scripts/benchmark.py` on 23 December 2026. The computer: Intel(R) Xeon(R) Processor @ 2.10GHz, 4 cores, no graphics card, Linux.

The picture is calculated on the processor, so more cores help. Decoding and encoding on a graphics card was not measured. The test clips are full of fine detail, which is hard work for the encoder. Each export runs in a program that was just started.

## Program

| What | Result |
|---|---|
| Size of the program | 83.0 MB |
| Start of the command line | 5 ms |
| Start of the MCP server until it answers | 7 ms |

## Editing

| What | Result |
|---|---|
| Import of two files | 58 ms |
| One finished 1080p frame at a random place, as a picture for an agent | 367 ms |
| 2,000 clips added in one call | 0.1 s |
| Undo of that | 1 ms |

## Export to H.264

| What | Result |
|---|---|
| 1080p, one clip | 17 frames per second (0.6 times real time) |
| 1080p, one clip with a look | 6 frames per second (0.2 times real time) |
| 1080p, look, picture in picture and a title | 7 frames per second (0.2 times real time) |
| 4K, one clip | 6 frames per second (0.2 times real time) |

## Memory

| What | Result |
|---|---|
| Most memory used by one of the programs above | 4.8 GB |

## Measured in other ways

24 December 2026, on the same computer, with a development build and other programs running (load 15 to 28 on 4 cores). A finished program on a quiet computer is faster. `scripts/benchmark.py` leaves this part as it is. The size of the program above is from before the finder of languages, which adds 10.5 MB.

### Sound under the playhead

How long after a jump to a random place its sound is ready, for 30 jumps in each film. Measured by `how_soon_a_move_is_heard` in `crates/vv-engine/tests/scrub.rs`. The window does not use it yet.

| Film | Median | Slowest |
|---|---|---|
| A title film, 1 minute | 4 ms | 79 ms |
| A vertical film, 1 minute | 0.3 ms | 68 ms |
| A tour, narrated | 37 ms | 162 ms |
| A film of quick cuts, 1 minute | 103 ms | 653 ms |
| A film of eight minutes | 158 ms | 430 ms |

A second round gave 138 and 679 ms for the quick cuts and 0.4 and 200 ms for the vertical film. A step by one picture takes under 8 ms in the median and 142 ms at worst. The first move after a film is opened takes up to 0.7 s.

### Heavy films and their light copies

Films of 10 seconds in 4K, 30 pictures a second, with a full picture every 8 seconds. Measured by `crates/vv-engine/tests/heavy.rs`. Where two numbers stand, the second is from another round while the computer was busier.

| What | H.264 | H.265 |
|---|---|---|
| Pictures dropped in play, original | 25 %, 41 % | 38 %, 1 % |
| Pictures dropped in play, light copy | 0 %, 0 % | 0 %, 0 % |
| A random place, original | 914 ms, 925 ms | 766 ms, 1702 ms |
| A random place, light copy | 37 ms, 41 ms | 26 ms, 42 ms |
| Time to make the copy | 28 s, 40 s | 25 s, 53 s |
| Size of the copy | 10 MB | 8 MB |

The dropped pictures of the original vary much from run to run, from 0 to 47 %.

### The window at rest

25 December 2026, with the film of 90 minutes and its light copies made. It was played for 25 seconds and then left alone for 80, on a private screen that is drawn by the processor. Without the change is the finished program, with it a development build.

| What | Before | Now |
|---|---|---|
| Memory of its own (anonymous) at rest | 934 MB | 569 MB |
| Times a second that a thread wakes at rest | 116 | 83 |
| Pictures drawn at rest in 10 seconds | 0 | 0 |
| Processor time at rest in 10 seconds | 0.04 s | 0.04 s |

After a minute in which nobody plays, moves the playhead, edits or has pictures read, decoded pictures, sound and finished layers are given back. The standing picture stays. What is needed again is read again.

### An export while other work waits

A film of 12 seconds in 720p. Medians of three runs.

| What | First round | Second round |
|---|---|---|
| The export alone | 5.5 s | 11.7 s |
| With files being measured beside it | 9.5 s | 18.9 s |
| With 30 files that wait until it is done, as it is now | 6.6 s | 11.5 s |

### Finding a moment

A made-up project of 150 files with 100 hours of speech, 789,717 words and 36,000 shots. Measured by `cost_of_a_hundred_hours` in `crates/vv-ai/tests/moments.rs`, medians of 15 searches.

| What | Result |
|---|---|
| Reading everything for the first time | 0.7 s |
| Reading it again from the cache, which takes 9 MB | 0.2 s |
| One rare word | 1.2 ms |
| Four words, one of them rare | 2.9 ms |
| The same with two spelling mistakes | 4.3 ms |
| A whole sentence of 15 words | 10 ms |
| The most frequent word, found 30,432 times | 20 ms |

A search of 10,000 words is cut after its first 300 letters. In a project with 40,000 different words it takes 41 ms.

### A film of 90 minutes

A made-up film of 5,392 seconds with 4,237 clips on six tracks in 1080p: 1,500 shots, 1,500 captions, 201 pictures and titles above them, and 1,036 pieces of sound, cut from 14 recordings, 27 pictures and one piece of music. Measured through MCP. Other work took the same four cores (load 5 to 20, and 14 to 36 for the exports), so a computer of your own answers sooner. The processor time says how much work it is: divide it by the cores that are free. Medians of three where a tool was asked three times.

| What | Answer after | Processor time |
|---|---|---|
| Timeline, media, captions, scenes, history, project | under 0.02 s | under 0.02 s |
| One frame of the finished film, first time and again | 0.3 s, 0.1 s | 0.14 s, 0.08 s |
| Strip of a whole film, first time and again | 1.2 s, 0.4 s | 3.6 s, 0.3 s |
| Strip of one minute, first time and again | 1.2 s, 0.4 s | 1.0 s, 0.3 s |
| Loudness of one minute | 0.5 s | 0.2 s |
| Loudness of the whole film | 7.5 s | 22 s |
| `film_check` | 33 s at load 7, 79 s at load 15 | 107 s |
| `reframe`, footage not looked at yet | a job after 40 s, the result after 6.5 min | 538 s |
| `reframe` to another shape, or in a later session of a saved film | 5 s | 5 s |
| `reframe` in a later session of a film that was not saved after the first one | 2 to 3 min | 165 to 200 s |
| `music_duck`, first time and again | 3.8 s, 0.1 s | 12 s, 0.05 s |

A picture of the film took 0.25 s alone and 0.35 s beside a running `film_check`, and playback kept its time.

Measured a second time on the same day, by someone who had not built it and at a load of 11 to 18, with the medians of three for the small ones: the strip of the whole film took 4.7 s at first, the loudness of the whole film 15 to 22 s, `music_duck` 12 s, `film_check` 40 s and 97 s (55 and 117 s of processor time), and the first `reframe` 6 min (552 s). The rest of the table was the same. The exports ran at 35 and 1.9 pictures per second.

**Export.** H.264 with sound, on the same shared computer:

| What | Pictures per second | Processor time per picture | Most memory |
|---|---|---|---|
| 320 x 180, 5 minutes | 35 | 0.02 s | 1.5 GB |
| 320 x 180, the whole film | 23 | 0.03 s | 1.9 GB |
| 1920 x 1080, one minute | 2.6 | 0.48 to 0.57 s | 2.5 GB |

Memory rises in the first half minute and then stays: 1.2 to 1.6 GB over the 95 minutes that the whole film took in 320 x 180. From these numbers the whole film in 1080p takes 17 to 20 hours of processor time, which is 4 to 5 hours on four free cores.

**Steadiness.** `scripts/steadiness.py` worked on this film for 60 minutes: 745 edits, 277 times back, 283 scrubs, 285 pieces of playback, 292 looks, 194 searches and 67 exports. Memory was 2.6 GB in the second third and 2.5 GB in the last (at most 4.0 GB), with 55 and 53 open files and 202 and 183 threads. The same reading took 8 ms and then 4 ms. A second run of 15 minutes, 769 calls, swung between 2.1 and 3.9 GB and came back to 2.2 GB each time. So short a run ends with "Not steady", because its thirds hold too few exports to compare (2.7 and 3.0 GB). Open files, threads and the time of a reading stayed the same.
