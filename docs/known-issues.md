# Known issues

Seen in development on AMD RDNA 4 (RX 9060 XT 16 GB). Other cards are untested and may show others.

| What you see | When | What helps |
| --- | --- | --- |
| Light stuttering | In dense parts of the city and on fast drives. You can feel it while the frame time figures look even. The cause differs by place. | Lower pedestrian and traffic density in F10. Leave Prepare shaders before play on. Close programs that load the processor or the disk. |
| A rare longer pause | At any time. In 45 minutes of flight on the tested system, three pictures took over 100 ms, the longest 217 ms. One of them came from a single long task of the game's engine. In 65 minutes of ordinary play with mods on the same PC there were nine, the longest 560 ms, and five of them waited for graphics programs. | No setting is known to help. |
| Late textures: a surface stays blurred for a moment, or there is a long pause while the world loads | It can happen on any drive, more often with the game on a slow one or with an extra read folder on a slower one. | Keep the game on an NVMe drive and leave the extra read folder off. |
| The game stands still for a second or more while the picture goes on | At high speed, when the drive the game is on slows down. On the test system one consumer NVMe drive fell to a fraction of its speed for one to three minutes at a time, and the game waits until the ground ahead is loaded. A healthy drive should not do this. | Put the game on another drive. No setting changes it. |
| Dark squares in a diagonal line across the picture, metal without reflections, rooms too dark | After the upscaling mode was changed in F10 while playing. Seen once, after several changes in a row. The cause is not known yet. | Restart the game. Choose the mode in the launcher before you start. |
| Cars flicker, or jump a little | At times, more often seen at night. Part of what was visible in benchmark flights came from the benchmark's camera. | No setting is known to help. A short video with the place helps to find it. |
| A long wait before the first play | At the first start, and after a new version, driver or graphics card. | Let it finish. The window shows how far it is. It took about 17 minutes with a six-core Ryzen 5 5500X3D, more on a slower processor. |
| The game crashes with mods, some mods do not load, or a key does two things | A mod can crash the game, keep the mods after it from loading, or use a key of VIceH, such as F9 or F10. | Turn the mods off and on again one at a time on the launcher's Mods page. Change the key in the mod, or in F10 under Display > Overlays. |
| A crash with large pages on | They are off by default. Long play, mod menus and multiplayer were not tested with them. | Turn them off and try again. Never use them in multiplayer. [When to leave them off](large-pages.md#when-to-leave-it-off). |
| Video memory runs out | At high texture settings on cards with less than 16 GB. | Lower Texture quality first. |
| Uneven motion with XeSS frame generation | In three benchmark flights at 3840x2160 with FSR upscaling, about 5,900 of 11,800 shown frames in each came at uneven intervals. The 1% low was 29.8 shown FPS, against 47.2 with FSR frame generation. The cause is not known yet. | Set Frame generation type to FSR in F10. It did not show this in the same test. |
| HDR cannot be chosen | Always. The PC renderer does not have it yet. | |
| No DLSS, Reflex or Ray Reconstruction | Always. They are not in the PC renderer. | FSR and XeSS are in F10. |

[Reporting issues](reporting-issues.md) says what a report needs. For a pause or late textures, add which drives the game and the caches are on. For a problem with motion, a short video says more than a frame rate.
