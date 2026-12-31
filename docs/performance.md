# Performance

The results are in [viceh-metrics](https://git.gtahub.st/VIceH/viceh-metrics), with the settings, every flight and the build they were measured with. Most of the first ones were flown with frame generation off, at 2560x1440 drawn at 67% and at 3840x2160 with an upscaler. Those with frame generation have tables of their own.

## What is measured

The benchmark flies the same route through the city and writes the time of every frame. It records

- average frames per second: all frames divided by the time they took;
- 1% low: 1000 divided by the mean of the slowest 1% of frame times in milliseconds;
- the 99th percentile, the frames above 33 ms, and pauses.

Beside each flight, the sensors of the PC are read once a second:

- processor: load, busiest core, nominal and effective clock, power, temperature and hotspot;
- graphics card: load, clock, memory clock, power, temperature, hotspot, memory temperature and fan.

A result gives the mean and the highest sample of each flight. Frames per watt of the card is derived from them: average frames per second divided by the card's mean power. Power is what the sensor reports, so it compares flights on one card and not two different cards. A sensor that gives no value is left empty.

The settings, the internal size and the state of upscaling and frame generation stand beside each result. Frames made by frame generation are not counted as drawn frames.

## Test runs so far

More than 800 runs of the game with VIceH, more than 60 hours in total, from 24 to 30 December 2026 on one PC. Nearly all were started by a script. The count comes from the logs that still exist, and the time includes loading. It covers every kind of test during development, not only the published benchmarks.

## The compiler profile (PGO)

The release is built with profile-guided optimisation:

1. A special build of the renderer counts which functions and branches run while it flies the reference route.
2. The release is compiled from the same source with those counts. The compiler spends its effort on the code that runs most, puts it close together and moves code that hardly runs out of the way.

**It is the same for every processor.** The profile is made once for a version, before the release. Nothing is recorded or compiled for your processor on your PC, and there is no setting for it.

**Large L3 caches, such as those of AMD's X3D processors.** VIceH does not look for such a processor and has no separate build for it. The processor fills its cache by itself while the game runs, and the cache is empty after each start. Code that lies close together takes less room in the caches of any processor. How much that brings on one with a large L3 cache, compared with one without, has not been measured.

**It has nothing to do with [large pages](large-pages.md).** The profile changes how the program is compiled. Large pages change how Windows hands out memory while the game runs. They need a helper with high rights and are off by default. The profile needs neither.

The profile covers VIceH's own code, not the game's. To make one, see [Building](building.md#build-with-a-compiler-profile).

## Rules for a fair comparison

1. Change one thing: the build, or one setting.
2. Fly once to warm up and throw that flight away. Do it again after a new build, driver or setting.
3. Alternate the order, A B B A, so that a PC that gets warmer does not favour one side.
4. Fly each side at least three times, and five when the difference is small.
5. Compare flight with flight. Two flights of the same build differ too. A difference no larger than that is no difference.
6. Keep every flight. If one is left out, say why. Being slow is not a reason.
7. Keep other programs away. A compiler, an update or a video spoils a flight.

## When a faster flight is worse

| What happened | How to notice |
| --- | --- |
| The world was emptier | Fewer files read, fewer textures, missing cars or people in the picture. |
| The game stood still while pictures went on | The frame rate is steady, but the motion is not. Look at a video. |
| The files came from another drive | Note the drive of the game, the caches and the extra read folder. |
| Something was compiled during play | The first flight after a change is slower. That is what the warm-up is for. |

## What to lower when it is slow

F9 shows whether the processor or the graphics card takes longer.

- Graphics card: choose an upscaler or a lower mode, then a lower graphics preset.
- Processor: lower pedestrian and traffic density.
- Video memory: lower Texture quality.

For contributors: [measuring a change](development/performance.md) and [diagnostics](development/diagnostics.md).
