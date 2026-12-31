# Architecture

## From start to a frame

The program maker checks the input executable against its pinned BLAKE3 hash and adds the metadata and entry point the PC library needs. Windows starts that generated program, which loads `hustler_game.dll` and enters it. The library prepares per-title data and settings, checks required files, installs input and system compatibility hooks, creates the Direct3D 12 device, loads the renderer pack, and enters the game's code.

Each frame, the game updates its world and settings. The renderer records graphics work on worker threads, resolves resources and pipelines, submits command lists to the graphics card, then presents the output. Input and sound run through their own PC crates; F9 and F10 panels draw over the output.

```mermaid
flowchart LR
    A[Local executable] --> B[Program maker]
    B --> C[Generated program]
    C --> D[Windows starts it, it enters hustler_game.dll]
    D --> E[Data, settings, input and system setup]
    E --> F[Direct3D 12 device and render pack]
    F --> G[World update]
    G --> H[Record command lists]
    H --> I[Submit to GPU]
    I --> J[Present frame with panels]
    J --> G
```

## Main crates

| Crate | Role |
|---|---|
| `apps/game` | `hustler` command and `hustler_game.dll` entry library |
| `hustler-pc` | Startup, renderer, settings and Windows system layer |
| `hustler-input` | Mouse, keyboard, controller and remapping |
| `hustler-sound` | Audio decode and playback support |
| `hustler-upscale` | FSR and XeSS integration |
| `larp-game` | Shared game settings, structures and hooks |
| `larp-core`, `larp-loader`, `larp-pe`, `larp-formats`, `larp-deflate` | Shared low-level utilities, executable handling, file formats and decompression |
| `larp-hle` | Earlier compatibility layer. The PC crate's build script takes the F10 menu and key tables from it |
| `larp-overlay` | Shared overlay drawing and performance display |

## Where to read

Start at `apps/game/src/main.rs` for the command and `apps/game/src/lib.rs` for the Windows entry library. Follow `crates/hustler-pc/src/start.rs` for startup, `crates/hustler-pc/src/render/` for frame setup and presentation, `crates/hustler-pc/src/panels/catalog.rs` for F10 grouping, and `crates/hustler-pc/src/settings/` for persisted options.

## Update, recording and presentation

The engine update runs systems and schedules tasks before their results reach the renderer. The [update timing hook](../crates/hustler-pc/src/engine/viceh_tick.rs) marks that work. The [engine worker queues](../crates/hustler-pc/src/engine/jobs.rs) and the renderer's recording work are separate. A thread can be busy while another task on the frame's dependency chain waits.

The [recorder](../crates/hustler-pc/src/render/recorder.rs) interprets draw and dispatch state, resolves views, and records lists. [Submission](../crates/hustler-pc/src/render/submit.rs) hands the lists to the appropriate Direct3D queue. [Layout tracking](../crates/hustler-pc/src/render/layouts.rs) keeps the accesses ordered when a texture changes use. [Screen handling](../crates/hustler-pc/src/render/screen.rs) fits the output and presents it. CPU work on later commands can overlap earlier GPU work. A delayed list can still leave the GPU idle.

## Memory and residency

[Device selection](../crates/hustler-pc/src/render/card.rs) checks capabilities such as Shader Model 6.6, resource binding, tiled resources, mesh shaders, ray tracing and GPU upload heaps. The code checks upload heap support directly. Resizable BAR is a relevant platform setting when that check fails.

[Renderer memory](../crates/hustler-pc/src/render/space.rs) backs engine addresses and resources with GPU-visible allocations. The [texture table](../crates/hustler-pc/src/render/textures.rs) tracks shape, views and allocation lifetimes so a command can hold its resource until the GPU is done. The [large pages helper](large-pages.md) concerns physical mappings used by the PC program. It does not increase video-memory capacity.

## Shader pack and pipelines

[Pack loading](../crates/hustler-pc/src/render/pack.rs) reads compiled programs and pipeline information. [Pipeline handling](../crates/hustler-pc/src/render/pipelines.rs) still has to create driver pipeline states. Preparation can move creation out of play, but a pipeline that is absent may still be created during play. See [building](building.md) for the current pack preparation boundary.

## Files, streaming and sound

[File reads](../crates/hustler-pc/src/system/reads.rs) handle request lanes, reading and decompression. The [stream path](../crates/hustler-pc/src/system/streams.rs) tracks work as data reaches the game. A read completing is distinct from a texture's mip levels being available on the GPU. That distinction matters when the world renders at a high frame rate with missing detail.

[Sound compatibility](../crates/hustler-pc/src/start.rs#L194) connects the engine to the PC sound implementation in [hustler-sound](../crates/hustler-sound). Keep audio glitches and timing measurements together when testing changes that move work between threads.

## Which thread owns the work

| Stage | Responsibility | Why the boundary matters |
| --- | --- | --- |
| Engine update and workers | Update world state and execute the tasks released by each system. | Their completion can determine when the next picture's records become available. Check [update timing](../crates/hustler-pc/src/engine/viceh_tick.rs) before blaming a GPU gap on the GPU itself. |
| World streaming and file readers | Schedule the world data the engine needs, read it, and decompress it before it lands. | Prioritizing the stream producer helps it continue issuing work under CPU contention. Finishing I/O does not complete a texture's upload. [Streams](../crates/hustler-pc/src/system/streams.rs), [reads](../crates/hustler-pc/src/system/reads.rs). |
| Renderer and recording workers | Turn engine draw and dispatch state into ordered command lists. Resolve resource bindings and pipelines. | A recorder may wait for a pipeline or data another thread produces. Cost across all recorders differs from the one chain that reaches submission last. [Recorder](../crates/hustler-pc/src/render/recorder.rs). |
| Submission and graphics queues | Schedule recorded work and retain objects that are still in use by the GPU. | A command list being submitted does not mean its resources can be reused. Fence completion establishes the lifetime boundary. [Submission](../crates/hustler-pc/src/render/submit.rs). |
| Presentation and audio | Present the completed picture. Send decoded and mixed audio to the output device independently. | Long update or submission gaps can affect picture pacing even when audio continues. [Screen](../crates/hustler-pc/src/render/screen.rs), [sound](../crates/hustler-sound). |

## Where to start debugging

| Symptom | Check first | Follow the source |
| --- | --- | --- |
| Camera stands or town loads late | Update intervals, read tails, stream landing and texture availability. | [Update](../crates/hustler-pc/src/engine/viceh_tick.rs), [reads](../crates/hustler-pc/src/system/reads.rs), [texture diagnostic](../crates/hustler-pc/src/render/viceh_late_tex.rs). |
| Wrong or missing picture | Check targets, bound views, layout transitions and fitted picture before testing a timing change. | [Recorder](../crates/hustler-pc/src/render/recorder.rs), [layouts](../crates/hustler-pc/src/render/layouts.rs), [screen](../crates/hustler-pc/src/render/screen.rs). |
| Slow draw or gap between lists | Separate recording and handoff timing from work measured on the card. Check whether the GPU had queued work when the gap began. | [GPU clock](../crates/hustler-pc/src/render/clock.rs), [submission](../crates/hustler-pc/src/render/submit.rs), [diagnostics](development/diagnostics.md). |
