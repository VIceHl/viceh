# Settings

<!-- contents -->
**Contents**

- [Files and keys](#files-and-keys)
- [Graphics](#graphics)
- [Display and overlay](#display-and-overlay)
- [The look](#the-look)
- [Controls and controller](#controls-and-controller)
- [Missing options](#missing-options)
- [Storage and startup](#storage-and-startup)
<!-- /contents -->

The F10 panel has Quick, Graphics, Display, Panels, Controls, Key bindings, Controller and Advanced tabs. The Classic design has no Quick and Panels tabs. It saves choices in the [data folder of the game](getting-started.md#where-the-files-are). Changes apply live where listed. Changes that rebuild renderer resources take effect at the next frame reset or restart.

## Files and keys

`settings.ini` is in the data folder of the game, beside the saves: `%APPDATA%\app.viceh.launcher\data\7952987A`, unless you chose another folder. [Where the files are](getting-started.md#where-the-files-are) has the rest. It stores graphics and overlay settings. Environment variables that name the same option override the file.

F10 opens or closes the settings panel. F9 cycles the performance overlay through Off, Simple and Full. F7 is the default first-person toggle. The menu key, first-person key and overlay key can be changed in Display > Overlays.

To restore the file defaults, close the game, back up and remove `settings.ini`, then start again. A missing file means defaults until a setting is saved. Environment overrides still take precedence. Key bindings have their own reset action in the Key bindings tab; controller button maps have a separate reset.

## Graphics

**The four quality presets of the launcher** (Max FPS, Performance, Balanced and Quality) choose FSR and turn on FSR frame generation at 2x. They also set the upscaling mode, texture quality, draw distance and the pedestrian and traffic density. **Default** uses TAAU without frame generation. After a preset you can still turn frame generation off by itself.

### Image quality

| Option | Choices and default | When it applies | Cost or requirement |
|---|---|---|---|
| Upscaling | TAAU (default), FSR, XeSS | At the next renderer frame reset | FSR and XeSS need their [libraries](launcher.md#libraries) and a supported driver. TAAU uses the game's own temporal scaler. |
| Upscaling mode | Ultra performance, Performance, Balanced, Quality, Ultra quality, Native; default Performance, half the width and height | At the next renderer frame reset | Lower modes draw fewer pixels and trade image detail for speed. Native draws at output size. XeSS adjusts to a scale step its library supports. Restart the game if the lighting looks wrong after a change while playing ([known issue](known-issues.md)). |
| Sharpness | Slider, default 20% | Live | Higher values make edges crisper and can create bright halos. |
| Sharpening filter | RCAS, NIS, CAS where compatible; default RCAS | Live | The menu hides filters that do not work with the selected upscaler. |
| Render resolution | 50%, 59%, 67%, 77%, 100%; default 67% | At start | This is used with TAAU. At 67%, the game's own default scale is left alone. |
| Graphics preset | Console, Low, Medium, High, Ultra; default Console | Most fields live; reflections at next start | Sets several shadow, lighting, reflection, water and effects values together. An Advanced-tab choice wins for its field. |
| Texture limits | Console, Low, Medium, High, Ultra; default Console | Live | Sets streaming and the maximum texture level for people, vehicles and weapons together. |

### Smoothness and response

| Option | Choices and default | When it applies | Cost or requirement |
|---|---|---|---|
| Frame generation | Off or 2x; default Off | At the next frame reset | Needs an upscaler. It adds input delay; the menu advises it only from 40 frames per second on. |
| Frame generation type | FSR or XeSS; default FSR | FSR can apply live; XeSS at restart | Both show one made picture for each drawn one, on AMD and NVIDIA cards. NVIDIA is untested. XeSS needs its [library](launcher.md#libraries) and a restart after changing type. With XeSS, frames are shown [at uneven intervals](known-issues.md). |
| V-Sync | Off or On; default Off | At start | Can remove tearing, with possible added input delay. |
| Keep picture shape | On or Off; default On | At start | On adds black bars to preserve the picture shape on a differently shaped display. Off stretches the picture. |

### Detail, textures and effects

| Option | Choices and default | When it applies | Cost or requirement |
|---|---|---|---|
| Texture quality | Quarter, Half, Full; default Full | Live as textures stream | Each step down halves streamed texture resolution and can reduce video-memory use. |
| Texture sharpness | Off, Soft, Sharp; default Sharp | At restart | Sharp retains small texture detail when upscaling. Soft can reduce shimmer on fine patterns. |
| 16x anisotropic filtering | On by default, or Off | At restart | Keeps surfaces sharper at shallow viewing angles; shader preparation may run again. |
| Full-detail reflections | Off by default, or On | At restart | Sharper reflections in water and glass; costs GPU time. |
| Draw distance | 20% to 150%; engine default | Live | Below 100%, some small objects are also hidden. |
| Pedestrian density | 0% to 150%; engine default | Live | Lower values reduce CPU simulation and drawing work in busy areas. |
| Traffic density | 0% to 150%; engine default | Live | Lower values reduce CPU simulation and drawing work in busy areas. |
| Ray tracing | On by default, or Off | At start | Off removes ray-traced work; some shading and reflections disappear. |
| Prepare shaders before play | On by default, or Off | At start | On compiles missing shaders before entering play. Off can move compilation stutter into play. |
| Pipelines kept in memory | Auto, 2048, 4096, 8192, 16384; Auto | At start | More entries can reduce waits in new areas and use more memory. |
| Recording threads | Auto, 5, 6, 7, 8; Auto | At start | Auto uses about half the available processors, capped by the listed choices. |
| Texture cache on disk | Off, 10, 20, 40, 80 GB; 20 GB | At start | Uses disk space to keep unpacked textures for later loads. |

The Effects group includes Motion blur, Depth of field, Colour filter, Vignette, Aim and speed vignette, Dark screen edges, Heat haze and Rain fix. Each starts from the engine's current value. The supported switches and colour-filter slider apply live.

## Display and overlay

The Screen group includes display mode and the frame-rate limit, 60 FPS unless changed. Brightness includes gamma. Resolution is set before play rather than changed by the renderer panel. The launcher's Auto takes the largest of 2560×1440, 1920×1080, 1664×936 and 1280×720 that fits the display. 3840×2160 can be chosen. The Camera group includes first-person view and its field of view.

The Overlays group has the menu key, first-person key, overlay mode, overlay key, corner, size, menu size, opacity and performance alerts. Defaults are F10 for the menu, F7 for first person, F9 for the overlay, top-right and 100% menu size. How they look is in [the look](#the-look). The overlay can be Off, Simple or Full; alerts can be Auto, Always or Off.

Overlay size choices are 75%, 100%, 125%, 150% and 200%. Menu size ranges from 75% to 150%; opacity ranges from 40% to 100%.

The F9 figures group has a switch for each figure of the Full overlay. The overlay grows and shrinks with them. A figure that is off is not asked for. Changes apply live. Each switch is kept in `settings.ini` under the key in the table, and the environment variable with the same name in capitals and `LARP_` before it (`LARP_F9_GPU_CLOCK=1`) wins over the file.

| Figure | Key | Default | What it shows, and where it is missing |
| --- | --- | --- | --- |
| All F9 figures | `f9_all` | Off | Everything below, whatever its own switch says. |
| Frame times | `f9_frames` | On | The graph, the 1% and 0.1% lows and the longest frame of the last minute. |
| CPU load | `f9_cpu_load` | On | The game's share and that of the whole PC. |
| CPU clock | `f9_cpu_clock` | Off | The average of all cores, from Windows' performance counters. |
| CPU power | `f9_cpu_power` | Off | In watts, from Windows' energy meter. Many PCs do not have one. |
| Busiest thread | `f9_busiest_thread` | Off | In percent of one core. |
| RAM in use | `f9_ram` | On | What the game has in memory now, with its large pages. |
| Reserved memory | `f9_ram_reserved` | On | What the game has asked Windows for. Much of it is never used, so it is larger than the RAM in use. |
| Large pages | `f9_large_pages` | Off | The memory the [viceh-lpages helper](large-pages.md) gave, and how much of it is in use. Only with large memory pages on: F10 has no row for it otherwise. "None" means that they were wanted and did not come; the log says why. |
| GPU load | `f9_gpu_load` | On | How busy the card is with everything that draws, from NVIDIA's driver or from Windows. |
| GPU clock | `f9_gpu_clock` | Off | From Windows. Missing with drivers that do not report it. |
| GPU temperature | `f9_gpu_temperature` | Off | From Windows. Missing with drivers that do not report it. |
| GPU power | `f9_gpu_power` | Off | In percent of the card's own limit, from Windows. Missing with drivers that do not report it. Watts are not shown. |
| VRAM | `f9_vram` | On | What the game uses, and what Windows lets it have. |
| What holds it back | `f9_limiter` | On | The graphics card, the processor or VRAM, whichever limits the frame rate. Not in the Classic design. |
| Stutters | `f9_stutters` | On | Frames of the last minute that took far longer than those before them. Not in the Classic design. |
| Picture size and upscaler | `f9_picture` | On | The size the game draws at, the size it shows, and the upscaler. Not in the Classic design. |

The figures need no administrator rights and no extra driver. They are read once a second, the processor's clock and power every two seconds, by the overlay's own thread, and only while the Full overlay is open. One that this PC does not give has no line, and after five seconds F10 says "Not available on this PC" beside its explanation. The launcher cannot know this and always shows the switch. There is no processor temperature, because Windows does not give it to programs without administrator rights.

## The look

The launcher has these options under Settings > Launcher > Look, and those of F9 under Settings > Display. In the game they are in F10, on the Panels tab, or on Display in the Classic design. F10 changes them at once. What is changed in the launcher shows in the launcher at once and in the game from its next start, but for the launcher's theme, which a running game follows. They are kept in `settings.ini`. The older renderer does not have them.

| VIceH, the default | VIceH-Marina |
| --- | --- |
| ![F10 in the VIceH design](images/panels/f10-viceh.png) | ![F10 in the VIceH-Marina design](images/panels/f10-marina.png) |

A design is a set of values for the options below it. An option that you set yourself keeps your value when the design changes; Auto goes back to the design's.

| Option | Key | VIceH | VIceH-Marina | Classic |
| --- | --- | --- | --- | --- |
| Design | `panel_design` | the default | a menu at the side, round corners, glass | the panels of earlier versions |
| Glass | `panel_glass` | Off | On | not there |
| Glass blur (Low, Medium, High) | `panel_blur` | Medium | Medium | not there |
| Bent edges | `panel_bend` | On | On | not there |
| Light edge | `panel_rim` | Off | On | not there |
| Round corners | `panel_round` | Off | On | not there |
| Slanted shapes | `panel_slant` | On | Off | not there |
| Calm accents | `panel_calm` | Off | On | not there |
| Overlay opacity (40% to 100%) | `overlay_opacity` | 80% | 60% | 100% |

These are the same in both new designs:

| Option | Key | Default | What it does |
| --- | --- | --- | --- |
| Panel colors | `panel_theme` | As in the launcher | The colors of F9, F10 and the notices: those of the launcher's theme, or one of the seven themes. A theme chosen in the launcher shows in the running game after a moment. |
| Keep text readable | `panel_readable` | On | Raises a panel's opacity where its text would be hard to read. |
| F9 opacity | `f9_opacity` | 40% | From 0%, only the figures, to 100%. On a black bar F9 is always solid. |
| F9 place | `f9_place` | Black bars | On a monitor wider than the picture F9 stands on the black bar. Over the picture is the other choice, and what happens without a bar. |
| Simple F9 | `f9_simple` | Card | A small card in a corner, or a bar: one line along the edge of the screen. |
| Bar over the picture only | `f9_bar_inside` | Off | Keeps the F9 bar from going across the black bars. |

Blur and bent edges do something only with glass on.

![The full F9 in the VIceH-Marina design](images/panels/f9-full.png)

![The simple F9 as a bar](images/panels/f9-bar.png)

The pictures show the panels over a drawn background, with example figures. They are no measurements.

## Controls and controller

Controls has three groups. Mouse has aim sensitivity (0.0004 to 0.0060, default 0.0015), weapon-wheel sensitivity (0.045 to 0.350, default 0.135), invert Y (off), and scroll-wheel weapon switching (on; requires Extra PC keys). Keyboard has sprint input (Tap, Hold A, Click or Hold), Extra PC keys (on), matching the controller layout (on), and button prompts (Auto, Keys, Xbox or PlayStation). Driving has keyboard vehicle controls (on), gas ramp (Off by default, then 0.3, 0.5, 0.7, 1 or 1.5 seconds), and camera auto-center (Off, Auto or Original; default Auto). F5 temporarily switches to on-foot controls while driving; F8 cycles camera auto-center modes. The aim sensitivity can also be adjusted with [ and ] while playing.

Key bindings are grouped as On foot, Combat, Vehicles, Aircraft, Phone and menus, and Minigames. Each binding can be changed in the panel. Defaults restores mouse and keyboard settings and every key binding.

Controller lets the player remap actions for on-foot, driving, boats, aircraft and shared menus. Press a new button to assign it; the old button takes the action that moved. The panel has no separate drone rows. Reset restores controller actions to their defaults.

There is no sound tab in F10. Use the game's own sound menu for its sound options.

## Missing options

HDR and its brightness controls are not connected to this PC renderer. The ultrawide toggle is unavailable. The program hides console settings it cannot read. Advanced > Engine overrides has not been tested on PC. DLSS, Ray Reconstruction, Reflex, Frame Warp and neural-rendering controls are not player options.

## Storage and startup

Keep the game files on a suitable drive. An extra read folder is optional and changes where the program reads game files. On a slower drive it can cause pauses. Leave the folder off when comparing builds unless you are testing it.

Large pages and shader preparation control different things. The optional [large pages helper](large-pages.md) maps selected CPU memory. Shader preparation builds or warms GPU pipeline state and can increase startup work. Keep both settings fixed when comparing frame times.
