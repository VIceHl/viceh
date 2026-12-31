# What changed in VIceH

This page lists what VIceH changes in the two projects it was made from: the Hustler renderer by CoinTosser and its contributors, from the [copy that skodar uploaded to GTAHub](https://git.gtahub.st/skodar/CoinTosser), and the port base VODKA v0.9.2. Each row says what is done, how, and where the source is. Work taken from other projects says so.

No row claims a speed. [Performance](performance.md) says where the measured results are.

<!-- contents -->
**Contents**

- [Preparation](#preparation)
- [Start](#start)
- [The world and its files](#the-world-and-its-files)
- [Processor](#processor)
- [Graphics card](#graphics-card)
- [Picture and window](#picture-and-window)
- [Input, sound and panels](#input-sound-and-panels)
- [Memory](#memory)
- [Finding faults](#finding-faults)
- [Compared with vodka-continued native 1.1.3](#compared-with-vodka-continued-native-113)
<!-- /contents -->

Most rows on scheduling can be switched for a whole run with `VICEH_OFF=<name>` or `VICEH_ON=<name>`. The names in the tables are those of [viceh_trial.rs](../crates/hustler-pc/src/engine/viceh_trial.rs). `VICEH_TRIAL=<name>` switches a change on and off every 0.3 seconds within one run and logs the frame times of both.

## Preparation

| Change | How it works | Default and source |
| --- | --- | --- |
| Preparing the shaders | `hustler prepare` reads every shader program in the game's archive and executable, translates it on the PC and writes one pack. A program the first translator cannot bind correctly goes to a second one. At the end the pack is compared with the programs of the game. If one is missing without a known reason, there is no pack. [How the pack is built](engineering/shader-pack.md). The flow is adapted from vodka-continued. | On. [prepare.rs](../apps/game/src/prepare.rs), [pack.rs](../crates/hustler-prepare/src/pack.rs) |
| The translator's limit in time | A program that keeps the translator busy for two minutes is left out and counted. The rest goes on. | On. [prepare.rs](../apps/game/src/prepare.rs) |
| A list of pipelines in the source | It holds hashes of programs and Direct3D settings, so the game does not have to be opened to record them. Every byte is checked against the range of its field. [What the list holds](engineering/pipeline-list.md). | On. [list.rs](../crates/hustler-prepare/src/list.rs) |
| Columns of shadow tiles | The programs that write lists of 16x16 screen tiles give the column nine bits. The second translator read eight, which drew stripes in distant ray traced shadows. It reads nine now. | On. [larp-shader-rays](../crates/larp-shader-rays/src) |

## Start

| Change | How it works | Default and source |
| --- | --- | --- |
| Compiling before play | A second process compiles every pipeline the game is known to create and keeps the result on disk. If the driver's compiler crashes on a program, only that process ends. The program is tried again alone, then written down and left out until the driver or the version changes. | On, can be skipped in the window. [prepare.rs](../crates/hustler-pc/src/render/prepare.rs), [compiled.rs](../crates/hustler-pc/src/render/compiled.rs) |
| The first picture waits | Pipelines that earlier runs drew with are loaded from disk before the opening begins. The window shows how far this is. | On, `VICEH_HOLD=0` skips it. [viceh_hold.rs](../crates/hustler-pc/src/render/viceh_hold.rs) |
| One loading window | It shows the step, a bar and a count, in 15 languages, and stays responsive because the work runs in other threads and processes. | On. [waiting.rs](../crates/hustler-pc/src/panels/waiting.rs) |

## The world and its files

| Change | How it works | Default and source |
| --- | --- | --- |
| The thread that brings in the world goes first | The engine has one thread that decides what to load. It stood below the 13 workers and got what they left. Now it stands before them. | On, `streams-before`. [viceh_ranks.rs](../crates/hustler-pc/src/engine/viceh_ranks.rs) |
| Reads ranked by how late they are | A thread that reads a file stands behind the threads a frame waits for while its read is in time. A late or urgent read moves it up. | On, `read-rank`. [reads.rs](../crates/hustler-pc/src/system/reads.rs) |
| Urgent reads owe nothing | Each kind of read pays for its turn. A burst of urgent reads kept its debt after everything was done, and the next urgent ones stood behind background reads. The count starts anew when nothing waits. Adapted from [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser). | On. [reads.rs](../crates/hustler-pc/src/system/reads.rs) |
| Reads that come while others are under way | The engine hands in reads in batches. Reads added to a stream while its earlier batch was still running could be lost when that batch ended, although the engine had been told they were there. A counter did not see this case on the reference route. Now they stay and go out with the next batch. Adapted from a fix by Ibn_razzi in [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued). | On. [streams.rs](../crates/hustler-pc/src/system/streams.rs) |
| Helpers for many reads | Twelve more threads read only when 24 or more reads wait, for example after a jump across the map. | On, `VICEH_READERS=<number>`. [reads.rs](../crates/hustler-pc/src/system/reads.rs) |
| Data that comes back stays unpacked | On a fast drive the engine drops parts of the world and wants them again seconds later. What is wanted a second time stays unpacked in a ring in memory and is copied the third time. The ring takes between 0 and 2 GiB, by how much memory the PC has. | On, `keep-streams`, `VICEH_STREAMS=<MiB>`. [viceh_streams.rs](../crates/hustler-pc/src/system/viceh_streams.rs) |
| Damaged bytes come from the drive | Data that does not unpack is read a second time, and a third time past Windows' copy of the file in memory. The log says which of the two was damaged. Not done while a mod changes what is read. Adapted from [Darner](https://git.gtahub.st/TrustNo1/Darner) by way of [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser). | On. [reads.rs](../crates/hustler-pc/src/system/reads.rs), [files.rs](../crates/hustler-pc/src/system/files.rs) |
| Unpacked textures on disk | Read again unpacked at the next run. The size is a setting. | 20 GB. [store.rs](../crates/hustler-pc/src/system/store.rs) |
| A copy of what is read, on a faster disk | For a game installed on a slow drive. Pieces are kept as they are read. If that disk stalls, the read goes to the game's own file. | Off, `VICEH_FAST_FOLDER=<folder>`. [viceh_fast.rs](../crates/hustler-pc/src/system/viceh_fast.rs), [viceh_leave.rs](../crates/hustler-pc/src/system/viceh_leave.rs) |
| Room for more things of the world | The engine stops when its pool of the plainest things is full. The pool is made twice as large. | On, `VICEH_POOLS=0` leaves it. [viceh_pools.rs](../crates/hustler-pc/src/engine/viceh_pools.rs) |

## Processor

| Change | How it works | Default and source |
| --- | --- | --- |
| Two long recording jobs cut in two | Most frames wait for one of two jobs: the lighting, or the far things. Each is split at a place where no render target is held, and a second thread takes the other part. The card gets the commands in the same order. | On, `divide-light` and `divide-far`. [viceh_split.rs](../crates/hustler-pc/src/engine/viceh_split.rs) |
| The thread that gives out a frame's jobs goes first | All workers need it, so it stands before them. | On, `render-before`. [viceh_ranks.rs](../crates/hustler-pc/src/engine/viceh_ranks.rs) |
| Whoever brings a missing texture goes first | Only while a recording thread waits for that texture. | On, `hurry-textures`. [viceh_trial.rs](../crates/hustler-pc/src/engine/viceh_trial.rs) |
| Built with a compiler profile (PGO) | A special build counts which code runs while it flies the reference route. The release is compiled again with those counts, so that the code that runs most is optimised harder and lies closer together. [What it does for a processor's cache](performance.md#the-compiler-profile-pgo). | In the release. A build of your own has it only [with a profile](building.md#build-with-a-compiler-profile). [ending.rs](../crates/hustler-pc/src/system/ending.rs) writes the counts |
| Counters on lines of their own | Many threads count what they do. The counters were in the same 64-byte cache lines as pointers that every draw reads. Each thread now has a line of its own. | On. [viceh_lines.rs](../crates/hustler-pc/src/render/viceh_lines.rs) |
| Views made once | A view is made in one heap and copied to the second, and one that shows nothing is always a copy. | On, `copy-views`. [views.rs](../crates/hustler-pc/src/render/views.rs) |
| Less work for the same result | Fewer shared counters and searches in the constant cache, the heaps and the streaming pool. Adapted from vodka-continued. | On, `shard-counts`, `retire-once`, `kept-words`, `backed-in-part`. [viceh_trial.rs](../crates/hustler-pc/src/engine/viceh_trial.rs) |
| How much of the processor the game takes | `auto` plans with every processor the game may use, `balanced` with two fewer, `light` with two thirds, to leave room for other programs. | `auto`, `VICEH_CPU=balanced` or `light`. [viceh_cpu.rs](../crates/hustler-pc/src/engine/viceh_cpu.rs) |

## Graphics card

| Change | How it works | Default and source |
| --- | --- | --- |
| Pipelines on AMD cards | AMD's driver keeps finished pipelines in files of its own and can lose them. VIceH notices this and compiles them again. It also bounds constants that programs read past their end, which this hardware does not do by itself. Preparation of pipelines, the work on the driver's cache and the ranks of the renderer's own threads are adapted from [hustler-amd](https://git.gtahub.st/Macko/hustler-amd). | On for AMD cards. [pipelines.rs](../crates/hustler-pc/src/render/pipelines.rs), [driver.rs](../crates/hustler-pc/src/render/driver.rs) |
| Copies over textures still being read | A copy into a texture waits for the draws that read it, and a group of barriers without a record counts as a wait for everything. Adapted from [Tequila](https://github.com/recompdev/tequila) by way of [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser). | On. [recorder.rs](../crates/hustler-pc/src/render/recorder.rs) |
| What a card lacks is named | At start VIceH checks each feature it needs and says which are missing. [Requirements](requirements.md#what-the-graphics-card-needs). | On. [card.rs](../crates/hustler-pc/src/render/card.rs) |

## Picture and window

| Change | How it works | Default and source |
| --- | --- | --- |
| The picture keeps its shape | The borderless window covers the monitor. The picture lies in its middle between black bars, and XeSS is told where it lies. | On, the setting is Keep picture shape. [screen.rs](../crates/hustler-pc/src/render/screen.rs) |
| Even steps | When the game cannot keep its rate, one frame can take half as long again as the next, which the eye sees as jitter. A picture that is early is held back a little, to steps the game does keep. A late one is never held. Adapted from vodka-continued. | On. [pace.rs](../crates/hustler-pc/src/render/pace.rs) |
| FSR and XeSS | The game calls four functions of an upscaler for its smaller console. VIceH answers those calls with AMD's or Intel's library for the PC. | Off. [upscale.rs](../crates/hustler-pc/src/render/upscale.rs) |
| The exposure's histogram | The dispatch that fills it waits for the one that empties it, which the engine does not ask for. Without the wait the picture can turn white. Adapted from [Tequila](https://github.com/recompdev/tequila) by way of [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser). | On, `LARP_EXPOSURE_UAV_BARRIER=0` leaves it out. [recorder.rs](../crates/hustler-pc/src/render/recorder.rs) |
| Lit windows far away | The draw of those windows waits for the dispatch that chooses them, which the engine does not ask for. Found by BUZZARDGTA and fixed by Obuk0 in VODKA; adapted from [Darner](https://git.gtahub.st/TrustNo1/Darner) by way of [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser). | On, `LARP_FAR_WINDOWS_WAIT=0` leaves it out. [recorder.rs](../crates/hustler-pc/src/render/recorder.rs) |
| Generated pictures | Pairs are shown from a queue of their own, the second half a frame after the first, so they do not wait behind the work of the next frame. | Off. [viceh_pace.rs](../crates/hustler-pc/src/render/viceh_pace.rs) |

## Input, sound and panels

| Change | How it works | Default and source |
| --- | --- | --- |
| Map keys act at the pointer | A key that acts on the map uses the place under the mouse. Only direction keys move the map's own cursor back to the middle. | On. [menumouse.rs](../crates/hustler-input/src/menumouse.rs), [pad.rs](../crates/hustler-input/src/pad.rs) |
| The pointer follows the picture | With black bars, the mouse is counted from the edge of the picture, not of the window. | On. [hustler-input](../crates/hustler-input/src) |
| Keyboard gas ramp | Holding the key opens the throttle over 0.3 to 1.5 seconds. | Off. [controls.rs](../crates/hustler-pc/src/panels/controls.rs) |
| F9 and F10 | F9 shows frame times. On a wide display it sits on the black bar beside the picture. F10 has the [settings](settings.md). | On. [panels](../crates/hustler-pc/src/panels) |
| Two designs | VIceH, and VIceH-Marina with a menu at the side, round corners and glass. The look of before is there as Classic. Each part of [the look](settings.md#the-look) can be changed by itself, in the launcher or in F10. | VIceH. [style.rs](../crates/hustler-pc/src/panels/style.rs), [look.rs](../crates/larp-overlay/src/look.rs), [look.ts](../launcher/src/look.ts) |
| Glass | The part of the picture behind a panel is made four times smaller, blurred in two steps and shown through the panel. Its brightness is held in a range over which the text can be read. A panel without glass costs nothing of this. | On in VIceH-Marina, off in VIceH. [viceh_glass.rs](../crates/hustler-pc/src/render/viceh_glass.rs) |
| Colors that follow the launcher | The launcher writes its colors to a small file, and the panels look at it once a second while they are open. | On. [colours.rs](../crates/hustler-pc/src/panels/colours.rs) |
| Sound threads | Two or three threads decode sound and compute the echo, in order of how soon each block is due, so the game's mixer never waits for a decoder. | On. [crew.rs](../crates/hustler-sound/src/crew.rs) |

## Memory

| Change | How it works | Default and source |
| --- | --- | --- |
| Large pages | A helper with the right Windows asks for hands the game memory in pages of 2 MiB for its program and its largest heaps. The processor then has fewer places to look up. [Risks and limits](large-pages.md). | Off. [viceh_pages.rs](../crates/hustler-pc/src/system/viceh_pages.rs), [viceh_image.rs](../crates/hustler-pc/src/system/viceh_image.rs) |
| Mods and large pages | Mods that change the program after it moved still can: the page they ask for becomes writable, the others stay as they are. | With large pages. [viceh_late.rs](../crates/hustler-pc/src/system/viceh_late.rs) |

## Finding faults

All of these are off unless a variable asks for them. [Diagnostics](development/diagnostics.md) has the commands.

| Tool | What it records | Source |
| --- | --- | --- |
| Ring | What every thread did around a stall. It is kept in memory and written only if there was one. | [viceh_ring.rs](../crates/hustler-pc/src/engine/viceh_ring.rs) |
| Graph | The tasks of a frame, to find the one the frame waits for. | [viceh_graph.rs](../crates/hustler-pc/src/engine/viceh_graph.rs) |
| Late textures | Textures on view that lack levels, and where the time went. | [viceh_late_tex.rs](../crates/hustler-pc/src/render/viceh_late_tex.rs) |
| The card's clock | Time on the graphics card by program and target, and the gaps between two lists. | [clock.rs](../crates/hustler-pc/src/render/clock.rs) |
| Seen | For each picture, what the game meant and when the screen had it. | [viceh_seen.rs](../crates/hustler-pc/src/render/viceh_seen.rs) |

## Compared with vodka-continued native 1.1.3

Both renderers come from Hustler. This table compares the source of tag [vodka-continued-1.1.3](https://git.gtahub.st/ClemEsBot1/vodka-continued/src/tag/vodka-continued-1.1.3). It is not a comparison of speed. Later versions differ: [1.1.4](https://git.gtahub.st/ClemEsBot1/vodka-continued/src/tag/vodka-continued-1.1.4/CHANGELOG.md) makes the native renderer the default for new installations with a GeForce RTX or Radeon RX 9000 card. The launcher of VIceH starts the other renderer of that project, which 1.1.4 calls Legacy.

| Area | vodka-continued 1.1.3 | VIceH |
| --- | --- | --- |
| Even steps | A pacer in `native/crates/hustler-pc/src/render/pace.rs`. | Adapted from it, with changes. |
| Cards without Resizable BAR | A separate path in `render/space.rs` and `render/twins.rs`. | Not supported. [card.rs](../crates/hustler-pc/src/render/card.rs) asks for upload heaps on the card. |
| DLSS, Streamline and Reflex | Paths in `render/streamline.rs` and `reflex.rs`. | Not in this renderer. FSR and XeSS are offered. |
| Radeon | Its [changelog](https://git.gtahub.st/ClemEsBot1/vodka-continued/src/tag/vodka-continued-1.1.3/CHANGELOG.md#L5) says the launcher keeps the native renderer closed on Radeon cards. Version 1.1.4 opens it for the RX 9000 series. | Tested on AMD RDNA 4 (RX 9060 XT 16 GB). Other Radeon cards are untested. |
| Black bars | In `render/screen.rs`. | The same idea, with the pointer, the map and the F9 figures placed to match. |
| Large pages | No helper found in the tag. | [A helper](large-pages.md), off by default. |
