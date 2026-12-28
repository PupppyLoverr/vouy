# Performance

Measured on 24 December 2026 with the release build of version 0.1.0, **before the design of today with tabs, boards and page history**. They have to be measured again. `scripts/measure.sh` prints them.

## Where

A virtual machine with 4 cores of an Intel Xeon at 2.80 GHz, 15 GB of memory, Ubuntu 24.04 and Linux 6.18. **There is no graphics card.** The screen is virtual (Xvfb, 1600 × 1000 at 60 Hz, the window 1280 × 800 at scale 1), and Mesa 25.2 draws in software with llvmpipe. No other work was running.

A computer with a graphics card will differ, above all in memory and in the time to draw. Nobody has measured that yet.

## Size

| | |
| --- | ---: |
| Program | 25.2 MB |
| Installed, with icons, documents and licenses | 26.0 MB |
| `.tar.gz` | 11.3 MB |
| `.deb` | 8.4 MB |

The goal was a package under 40 MB. Fonts, icons and the Zig library are inside the program. Not counted are the libraries of the system: the C library, OpenGL, X11 and the keyboard.

## Memory

| | Resident | Of it files of the graphics driver |
| --- | ---: | ---: |
| Empty workspace, at rest | 128 MB | 64 MB |
| 500 pages, 1000 tasks, 500 events and a canvas with 2000 objects, on Home | 133 MB | 64 MB |
| The same with the canvas open, after moving around | 142 MB | 64 MB |
| Empty workspace, 2560 × 1600 at scale 2 | 161 MB | |
| For comparison, `glxgears` in a window of the same size | 101 MB | 67 MB |

**The goal of 100 MB at rest is not reached here.** `glxgears` draws three gears and nothing else, and needs 101 MB with this driver. What Aevora adds to that is about 30 MB. With a real graphics driver the total should be lower, but that is an estimate until someone measures it.

At rest the app uses no processor time: 0 of 1000 ticks in 10 seconds. Once a minute, Home, Tasks and the calendar draw one frame, because the time moves on. While the timer of a task is shown and runs, it is one a second.

## Start

| | |
| --- | ---: |
| First frame, nothing cached, as after a restart | 0.29 s |
| First frame, empty workspace | 0.12 s |
| First frame, the large workspace from above | 0.21 s |

The first line is counted from the command, the median of 3 starts. The others are counted from the start of the program, the median of 5.

## Typing and moving

Processor time of one frame, in milliseconds. A screen with 60 Hz leaves 16.7 for each.

| | Median | 95 of 100 under |
| --- | ---: | ---: |
| Typing in a note | 3.3 | 4.5 |
| Moving over the canvas, all 2000 objects in view | 3.7 | 8.6 |
| Moving over the canvas at 100 % | 7.3 | 7.9 |

This is the time from the start of a frame until its drawing commands are handed over. It leaves out what the graphics driver, the window system and the screen add, so it is not the whole time from a key to the screen. At 100 % there are fewer objects but larger text and more pixels, which costs more with a driver that draws in software.

## Files

The workspace from above, 4 MB on the disk. Median of 9 runs, with every write flushed to the disk.

| | |
| --- | ---: |
| Open the workspace | 21 ms |
| Open the canvas with 2000 objects | 21 ms |
| Change a note and save it | 1.0 ms |
| Change one of 1000 tasks and save the list | 5.3 ms |
| Move an object on the canvas and save it | 0.7 ms |
| Read everything for the search, once after the start | 45 ms |
| Search for a word | 1.3 ms |
| Export everything as a zip | 38 ms |
| Restore it | 44 ms |

Saving happens on its own thread, so a slow disk does not slow down typing. Export and restore do hold the window up, see [limitations](limitations.md).

Numbers change by a third from run to run on this machine.

How much the Zig part brings is in [Zig](zig.md#how-fast-it-is).

## What keeps it small

- Only what is in view is laid out and drawn, in long lists, long pages and on the canvas.
- The window sleeps until something happens. There is no timer that draws.
- Texts of pages are read when they are needed. A canvas is read when it is opened, and closed again after eight others.
- One UI library, no browser and no database.
