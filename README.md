<h1 align="center"><img src="docs/images/readme/banner.svg" width="100%" alt="VIceH"></h1>

<p align="center">
  <a href="CHANGELOG.md"><img src="docs/images/readme/badge-status.svg" alt="Status: release candidate"></a>
  <a href="docs/requirements.md"><img src="docs/images/readme/badge-windows.svg" alt="Platform: Windows 11"></a>
  <a href="docs/architecture.md"><img src="docs/images/readme/badge-direct3d.svg" alt="Graphics: Direct3D 12"></a>
  <a href="docs/requirements.md#tested-system"><img src="docs/images/readme/badge-tested.svg" alt="Tested on: AMD RX 9060 XT"></a>
  <a href="LICENSE"><img src="docs/images/readme/badge-license.svg" alt="License: GPL-3.0"></a>
</p>

<p align="center">
  Direct3D 12 Windows port based on Hustler and VODKA, developed and tested on AMD RDNA 4.<br>
  <a href="docs/getting-started.md">Getting started</a> ·
  <a href="docs/requirements.md">Requirements</a> ·
  <a href="docs/known-issues.md">Known issues</a> ·
  <a href="docs/README.md">All documents</a>
</p>

<!-- state -->
> [!NOTE]
> **This is `dev`, with the newest source, which can be broken.** To play, get the release candidate `0.9.2-vh.1-rc1` from the [releases](https://git.gtahub.st/VIceH/viceh/releases). It is tested on AMD RDNA 4 (RX 9060 XT 16 GB).
<!-- /state -->

This repository has no game files, game code, saves or console SDK in it. The project has no connection with the game's developer or publisher.

<!-- contents -->
**Contents**

- [What it is](#what-it-is)
- [Benchmarks, frame generation off](#benchmarks-frame-generation-off)
- [Benchmarks at 4K, FSR Quality, frame generation off](#benchmarks-at-4k-fsr-quality-frame-generation-off)
- [Benchmarks, frame generation: FSR 2x](#benchmarks-frame-generation-fsr-2x)
- [Before you start](#before-you-start)
- [What to expect](#what-to-expect)
- [The parts](#the-parts)
- [What VIceH adds](#what-viceh-adds)
- [Large pages: read this first](#large-pages-read-this-first)
- [Help, and use in other ports](#help-and-use-in-other-ports)
- [For developers](#for-developers)
- [Credits](#credits)
- [AI disclosure](#ai-disclosure)
- [The name VIceH](#the-name-viceh)
- [Licence](#licence)
<!-- /contents -->

## What it is

VIceH makes a Windows program and a shader pack on your PC, from your own installed copy of the game, and starts them. The game's files are only read. What is made from them stays on your PC.

It builds on two projects. The compatibility layer comes from **VODKA v0.9.2**. The renderer began as **Hustler**, a Direct3D 12 renderer by CoinTosser and its contributors, taken from the [copy that skodar uploaded to GTAHub](https://git.gtahub.st/skodar/CoinTosser). The launcher can also install and start the renderer of [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued), which is a project of its own, with its own folder, settings and issue tracker.

## Benchmarks, frame generation off

**Frame generation: off.** One PC, Ryzen 5 5500X3D and RX 9060 XT 16 GB, 2560x1440 drawn at 67% with the game's TAAU. The route is the reference track of VIrage 0.7.3.post1. VIceH is developed on this PC, the others are not. Another PC can give another result.

<table>
<thead><tr><th>Port</th><th>Flights</th><th>Average, FPS</th><th>1% low, FPS</th><th>Frames over 33.3 ms, per flight</th></tr></thead>
<tbody>
<tr></tr>
<tr><td><b><a href="https://git.gtahub.st/VIceH/viceh">VIceH</a> 0.9.2-vh.1-rc1</b></td><td><b>3</b></td><td><b>53.6 (52.2 to 54.7)</b></td><td><b>31.1 (29.6 to 32.2)</b></td><td><b>58.0 (26 to 106)</b></td></tr>
<tr><td><a href="https://git.gtahub.st/Macko/hustler-amd">Hustler-AMD</a> 1.1, profile "none"</td><td>3</td><td>47.9 (47.0 to 48.4)</td><td>26.8 (26.1 to 27.4)</td><td>341.0 (311 to 359)</td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/skodar/CoinTosser">CoinTosser</a> V1 release 3</td><td>3</td><td>47.1 (46.7 to 47.6)</td><td>26.5 (26.2 to 26.9)</td><td>422.0 (417 to 428)</td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/ClemEsBot1/vodka-continued">vodka-continued</a> 1.1.4, Native renderer</td><td>3</td><td>46.9 (46.0 to 48.5)</td><td>26.6 (25.7 to 27.6)</td><td>537.3 (365 to 646)</td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/InternalEXE/coroq">Coroq</a> 1.6.1</td><td>3</td><td>42.0 (41.9 to 42.2)</td><td>21.4 (19.1 to 23.3)</td><td>1868.7 (1738 to 1971)</td></tr>
</tbody>
</table>

Each cell is the mean of the flights, with the lowest and the highest in brackets. A frame over 33.3 ms means that the picture ran below 30 FPS for that moment. Sorted by average FPS, the highest first. If the brackets of two ports overlap, this test shows no difference between them. "CoinTosser" in the tables is Hustler by CoinTosser and its contributors, in the [copy that skodar uploaded to GTAHub](https://git.gtahub.st/skodar/CoinTosser).

### Light, medium and heavy parts, frame generation off

<table>
<thead><tr><th>Average FPS</th><th>Light</th><th>Medium</th><th>Heavy</th></tr></thead>
<tbody>
<tr></tr>
<tr><td><b><a href="https://git.gtahub.st/VIceH/viceh">VIceH</a> 0.9.2-vh.1-rc1</b></td><td><b>67.2 <sub>1% low 51.0</sub></b></td><td><b>55.9 <sub>1% low 40.4</sub></b></td><td><b>46.1 <sub>1% low 29.5</sub></b></td></tr>
<tr><td><a href="https://git.gtahub.st/Macko/hustler-amd">Hustler-AMD</a> 1.1, profile "none"</td><td>61.2 <sub>1% low 41.8</sub></td><td>50.5 <sub>1% low 36.7</sub></td><td>40.4 <sub>1% low 25.4</sub></td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/skodar/CoinTosser">CoinTosser</a> V1 release 3</td><td>59.8 <sub>1% low 40.2</sub></td><td>48.5 <sub>1% low 36.1</sub></td><td>40.3 <sub>1% low 25.0</sub></td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/ClemEsBot1/vodka-continued">vodka-continued</a> 1.1.4, Native renderer</td><td>61.0 <sub>1% low 43.7</sub></td><td>49.0 <sub>1% low 36.0</sub></td><td>39.3 <sub>1% low 25.2</sub></td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/InternalEXE/coroq">Coroq</a> 1.6.1</td><td>57.5 <sub>1% low 30.0</sub></td><td>43.7 <sub>1% low 32.7</sub></td><td>33.9 <sub>1% low 20.8</sub></td></tr>
</tbody>
</table>

The parts of the route are sorted by their mean frame time over all ports together, the fastest third is Light and the slowest is Heavy. Light: island road and port road; Medium: house and coast; Heavy: downtown and fast drive. The ports stand in the order of the table above.

[By part of the route, every flight and the raw frame times](https://git.gtahub.st/VIceH/viceh-metrics/src/branch/main/runs/2026-12-30-ports-1440p)

## Benchmarks at 4K, FSR Quality, frame generation off

**Frame generation: off.** The same PC, 3840x2160 with FSR Quality, drawn at 2560x1440. The route is another one, a single fast drive of 172 seconds, so these figures cannot be compared with the ones above.

<table>
<thead><tr><th>Port</th><th>Flights</th><th>Average, FPS</th><th>1% low, FPS</th><th>Frames over 33.3 ms, per flight</th></tr></thead>
<tbody>
<tr></tr>
<tr><td><b><a href="https://git.gtahub.st/VIceH/viceh">VIceH</a> 0.9.2-vh.1-rc1</b></td><td><b>3</b></td><td><b>32.7 (32.6 to 32.8)</b></td><td><b>26.5 (26.2 to 27.1)</b></td><td><b>608.0 (580 to 637)</b></td></tr>
<tr><td><a href="https://git.gtahub.st/Macko/hustler-amd">Hustler-AMD</a> 1.1, profile "none"</td><td>3</td><td>30.5 (30.5 to 30.5)</td><td>23.9 (23.0 to 24.7)</td><td>2230.3 (2205 to 2255)</td></tr>
<tr></tr>
<tr><td><a href="https://git.gtahub.st/ClemEsBot1/vodka-continued">vodka-continued</a> 1.1.4, Native renderer</td><td>3</td><td>30.4 (30.4 to 30.5)</td><td>23.4 (23.0 to 23.6)</td><td>2376.7 (2369 to 2390)</td></tr>
</tbody>
</table>

Read this table like the first one. vodka-continued and Hustler-AMD overlap, so this test shows no difference between them. CoinTosser and Coroq were not flown with these settings.

[Settings, every flight and what this does not show](https://git.gtahub.st/VIceH/viceh-metrics/src/branch/main/runs/2026-12-30-ports-4k-fsr-quality)

## Benchmarks, frame generation: FSR 2x

**Frame generation: FSR 2x.** Shown FPS count the generated frames. The same PC, 3840x2160 with FSR Performance, drawn at 1920x1088. The route is the fast drive of the table above. Shown FPS are not drawn FPS, so these figures cannot be compared with any table above.

<table>
<thead><tr><th>Port</th><th>Flights</th><th>Shown FPS (generated frames included)</th><th>Drawn by the game, FPS (half, derived)</th><th>1% low, shown FPS</th><th>Shown frames over 33.3 ms, per flight</th></tr></thead>
<tbody>
<tr></tr>
<tr><td><b><a href="https://git.gtahub.st/VIceH/viceh">VIceH</a> 0.9.2-vh.1-rc1</b></td><td><b>3</b></td><td><b>66.6 (66.6 to 66.7)</b></td><td><b>33.3</b></td><td><b>47.2 (46.3 to 48.6)</b></td><td><b>0.7 (0 to 1)</b></td></tr>
<tr><td><a href="https://git.gtahub.st/Macko/hustler-amd">Hustler-AMD</a> 1.1, profile "none"</td><td>3</td><td>63.1 (63.1 to 63.2)</td><td>31.6</td><td>46.4 (45.1 to 48.6)</td><td>2.0 (0 to 4)</td></tr>
</tbody>
</table>

Each cell is the mean of the flights, with the lowest and the highest in brackets. FSR 2x shows one made picture for each drawn one, so the game itself draws half of the shown frames. The 1% lows of the two ports overlap, so this test shows no difference there. Other ports were not flown with frame generation.

[Settings, every flight and what this does not show](https://git.gtahub.st/VIceH/viceh-metrics/src/branch/main/runs/2026-12-30-ports-4k-fsr-performance-fsr-2x)

## Before you start

- You need your own installed copy of the game, in the one version VIceH knows. It checks the files first and refuses any other.
- The graphics card needs hardware ray tracing, mesh shaders and Resizable BAR. The full list is in [requirements](docs/requirements.md).
- Back up your saves and keep the copy outside the installation.
- Download VIceH only from the [releases of this repository](https://git.gtahub.st/VIceH/viceh/releases) or their [copy on GitHub](https://github.com/VIceHl/viceh/releases). VIceH has no other website. Compare the SHA-256 of the file with the one in the release description: `Get-FileHash .\<archive>.zip -Algorithm SHA256`.
- Antivirus programs can flag a program that is made on your PC or that changes memory in its own process. [What VIceH touches](docs/what-it-touches.md) lists every such change and how to undo it.

[Getting started](docs/getting-started.md) goes through the steps. [The launcher](docs/launcher.md) explains its screens.

## What to expect

Tested on AMD RDNA 4 (RX 9060 XT 16 GB) with Windows 11. NVIDIA, Intel and other AMD cards are untested, and so is Windows 10. Linux was not tested.

Up to 30 December 2026, VIceH went through more than 800 test runs of the game, more than 60 hours in total.

The first preparation took about 17 minutes with a six-core Ryzen 5 5500X3D. A slower processor takes longer. It is done once for each version, card and driver.

[Performance](docs/performance.md) describes how the [benchmarks](#benchmarks-frame-generation-off) are measured. [Known issues](docs/known-issues.md) lists what goes wrong and what helps.

Do not count on long support. VIceH is made by a player for other players, and nobody has promised to maintain it for long. See it as a placeholder: a place to work out improvements that the community of ports can take and use. The licence lets anyone carry it on, and [help is welcome](#help-and-use-in-other-ports).

## The parts

| Part | What it does |
| --- | --- |
| Launcher | Finds the game, prepares it, keeps your settings and starts it |
| Program maker and preparation | Writes the Windows program and [translates the game's shaders](docs/engineering/shader-pack.md) |
| Renderer | Replaces the game's graphics layer and calls Direct3D 12 directly |
| System layer | Sound, input, files and saves for Windows, and the F9 and F10 panels |

## What VIceH adds

Each line names one change to the projects it builds on. [Changes](docs/changes.md) has all of them, with how they work, their defaults and the source files.

- **Two shader translators.** Preparation translates the game's shaders on your PC. What the first translator cannot express goes to the second. [Shader pack](docs/engineering/shader-pack.md)
- **Pipelines ready before play.** A [list of pipelines](docs/engineering/pipeline-list.md) comes with the source, so your graphics driver can compile them before the first drive. A separate process compiles, and it goes on where it stopped.
- **The world is read first.** The one thread that brings the world in runs ahead of the engine's workers, and threads that read files get a rank by how late their read is.
- **Less unpacking.** Parts of the world that come back within seconds are kept unpacked in memory. Unpacked textures are kept on disk, up to a size you choose.
- **Recording in parallel.** The two longest recording jobs of a frame are each cut in two, so that two threads share them.
- **Built from a recorded flight.** The compiler is told which code runs most in the game and arranges the program by that (PGO). It is part of the release, for every processor, and there is nothing to switch on. [How it works](docs/performance.md#the-compiler-profile-pgo)
- **The picture keeps its shape.** Borderless mode covers the monitor and puts black bars beside the picture. The pointer, the map and the F9 figures follow.
- **AMD cards.** VIceH is developed on a Radeon card. It handles pipelines the driver's compiler fails on, and bounds memory reads that this hardware does not bound by itself. Part of this comes from [hustler-amd](https://git.gtahub.st/Macko/hustler-amd).
- **Two designs** for the launcher, F9 and F10, seven themes, and a switch for each part of the look. [The look](docs/settings.md#the-look)
- **FSR and XeSS** for upscaling and frame generation. Both are off by default. The launcher's quality presets turn on FSR with frame generation. [Presets](docs/settings.md#graphics)
- **Large pages**, off by default: a [small helper](docs/large-pages.md) lets the game keep its most used memory in pages of 2 MiB. Read the next section before you install it.

### The two designs

**VIceH is the default**, in the launcher and in the game. You can choose VIceH-Marina in the launcher under **Settings**, **Launcher**, **Look**, or in the game in F10 on the **Panels** tab. The pictures show F10 over a drawn background.

| | Launcher | F10 in the game |
| --- | --- | --- |
| **VIceH-Marina**, optional | ![The Play page in the VIceH-Marina design](docs/images/launcher/marina-play.png) | ![F10 in the VIceH-Marina design](docs/images/panels/f10-marina.png) |
| **VIceH**, the default | ![The Play page in the default VIceH design](docs/images/launcher/viceh-play.png) | ![F10 in the default VIceH design](docs/images/panels/f10-viceh.png) |

### F9 on a wide monitor

F9 shows the figures while you play. On a monitor wider than the picture it can stand on the black bar, or be one line over the picture. Both pictures are of the same 3440x1440 screen with a 2560x1440 picture. **Example values. The background is a drawing, not the game.**

The full F9 on the right black bar, with every figure switched on:

![A 3440x1440 screen with a black bar on each side of the picture. The full F9 stands on the right bar and covers nothing of the picture, a drawn coast road at sunset with palms, hotels and an old teal pickup.](docs/images/panels/f9-screen-full.jpg)

<details>
<summary>The full F9 up close</summary>

![The full F9 from top to bottom: frame rate, frame time and its graph, lows, longest frame, stutters, then CPU, RAM, GPU and VRAM with their details, and at the end the render size, output size, upscaler and shaders ready.](docs/images/panels/f9-tall.png)

</details>

The simple F9 as a bar that ends where the picture does:

![The same screen and drawing. F9 is one line along the top of the picture with frame rate, 1% low, frame time, CPU, GPU and VRAM. Both black bars are empty.](docs/images/panels/f9-screen-bar.jpg)

Which figures it shows, how solid it is and where it stands are in F10 on the **Panels** tab. [All its options](docs/settings.md#the-look)

## Large pages: read this first

> [!CAUTION]
> `viceh-lpages` runs with high Windows rights each time the game starts with it. **If you cannot audit its code, or do not trust it, do not install it at all.** The gain measured so far is small and not worth the worry for an ordinary player. VIceH runs in full without it, and the release does not carry it. Never use it in multiplayer.

**You are invited to audit this repository**, above all the helper in [`apps/pages`](apps/pages/src/main.rs). A report that it is not malicious is as welcome as a security hole or an idea that makes it more stable. [How to report an audit](docs/large-pages.md#audits-are-welcome)

## Help, and use in other ports

**VIceH is glad of any help**, and it does not have to be code. A test on another card, a correction, an improvement, an audit or just what it was like to play with it: all of them are useful. Open an issue on [GTAHub](https://git.gtahub.st/VIceH/viceh/issues) or [GitHub](https://github.com/VIceHl/viceh/issues), or read how to [send a change](CONTRIBUTING.md).

**Other ports are free to take what helps them.** VIceH is happy when one of its fixes or improvements makes another port better. Take it under the [licence](#licence), and:

- for what is new in VIceH, credit VIceH in the way that suits you;
- for what VIceH took from another port, credit that port first, even where VIceH has improved it since.

[Changes](docs/changes.md) and [Credits](docs/credits.md) say which is which.

## For developers

| To | Read |
| --- | --- |
| build and package | [Building](docs/building.md) |
| find where something happens | [Architecture](docs/architecture.md) |
| check a change | [Testing](docs/development/testing.md) |
| send a change | [Contributing](CONTRIBUTING.md). Every pull request has an [AI disclosure](CONTRIBUTING.md#ai-disclosure) |
| let a coding agent work here | [AGENTS.md](AGENTS.md) |

## Credits

Most of what is here was begun by others: **VODKA** by its developers and contributors, on top of [VIctory](https://git.gtahub.st/github/Marvisak--VIctory) by Marvisak, and **Hustler** by CoinTosser and its contributors. Hustler was taken from the [copy that skodar uploaded to GTAHub](https://git.gtahub.st/skodar/CoinTosser). The launcher's preparation flow and the even steps in which pictures are shown are adapted from [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued). Work for AMD cards comes from [hustler-amd](https://git.gtahub.st/Macko/hustler-amd) by Macko and pyrodonkey.

[Credits](docs/credits.md) names every project and person, with what came from them.

## AI disclosure

- **People:** analysis, planning, decisions, and testing in the game.
- **Code, documentation, automated and scripted tests:** mostly Claude Opus 5.6 via Claude Code (with T3 Code harness).

This is about the work done for VIceH, not about the projects it builds on.

## The name VIceH

**Do not use the name VIceH for a project, download, website, account or server of your own, and do not pass yourself off as VIceH.** To say that something is based on VIceH, or works with it, is fine.

This protects players from malware and scams that borrow a known name:

- VIceH is published only at [git.gtahub.st/VIceH](https://git.gtahub.st/VIceH/viceh) and [github.com/VIceHl](https://github.com/VIceHl/viceh). Compare the SHA-256 of a download with the one on the release page.
- VIceH has no cryptocurrency, token or coin. Anything of that kind under its name is a scam.

Seen a copy that pretends to be VIceH? Tell it in an [issue](https://git.gtahub.st/VIceH/viceh/issues).

## Licence

[GNU GPL, version 3 or later](LICENSE). Parts from others keep their own notices, listed in the [credits](docs/credits.md).
