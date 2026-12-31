# Credits and licences

<!-- contents -->
**Contents**

- [Project origins](#project-origins)
- [Port-base contributions](#port-base-contributions)
- [Other adapted projects](#other-adapted-projects)
- [Design ideas](#design-ideas)
- [Licence evidence](#licence-evidence)
<!-- /contents -->

The renderer began with Hustler, by CoinTosser and its contributors. Its source was taken from the [copy that skodar uploaded to GTAHub](https://git.gtahub.st/skodar/CoinTosser). skodar claims no authorship of it. A public repository of CoinTosser's own was not found. The program and its compatibility work build on VODKA v0.9.2. The people below made both possible.

## Project origins

| Project or person | Contribution |
|---|---|
| Hustler core, CoinTosser and its contributors | Starting PC renderer and Hustler implementation |
| VODKA port base, its previous developers and contributors | Direct source base and accumulated compatibility, launcher and renderer work |
| [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) | Adapted picture steps, five changes and two fixes, plus renderer choice and launcher setup. The preparation flow is by Ibn_razzi (base program, shader maker, pack tool) and ClemEsBot1 (launcher stages and progress). The fix for reads that could be lost between two batches is by Ibn_razzi |
| [VIctory](https://git.gtahub.st/github/Marvisak--VIctory), Marvisak and contributors | Original Xbox Series compatibility layer used as the port-base foundation |
| [XCL](https://git.gtahub.st/github/xcl-dev--xcl), ivall and contributors | Reference for title behavior; resulting fixes were made in VIctory-derived code |
| [larpcity/larp](https://git.gtahub.st/github/git.larpcity.xyz--larpcity--larp) contributors | CPU, GPU, shader and correctness work carried into the port base |
| [hustler-amd](https://git.gtahub.st/Macko/hustler-amd), Macko and pyrodonkey | AMD pipeline preparation, driver-cache work and renderer thread priorities adapted into the renderer |
| Hustler, CoinTosser and its contributors, from the [copy that skodar uploaded to GTAHub](https://git.gtahub.st/skodar/CoinTosser) | Shader translator files `rayquery.rs` and `det.rs`, used by the second translator (`larp-shader-rays`) |
| [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) native renderer | Carries the same translator files (`native/crates/larp-shader`) |

## Port-base contributions

These came with VODKA v0.9.2, the base VIceH was made from. Their notices still apply.

| Project or contributor | Work carried forward |
|---|---|
| frizzynero, [Whiskey](https://git.gtahub.st/github/nerofrizzy--Whiskey) | Shader-cache write fallback and optional sun-shadow tile packing |
| oVolkra | 3D texture mip layout across depth blocks |
| wh0am-i | Retaining warm pipeline lists across configurations |
| borxR | Save read-size checks |
| YCX81 | Launcher diagnostics for missing imports |
| CreativeNa | Reported shader compiler compatibility issue |
| [VGLALALA/vodka-rdna](https://git.gtahub.st/VGLALALA/vodka-rdna) | Radeon shader workaround identification and renderer adaptations |
| [tomk134/vodka-fw](https://github.com/tomk134/vodka-fw) | Frame Warp controls, predictor and defaults |
| [joshdude/PengVIn](https://git.gtahub.st/joshdude/PengVIn) | Linux PCIe and Resizable BAR diagnostics, log search and sharded texture cache |
| [larp-more-better](https://github.com/larp-more-better/larp-more-better), including EmanuelErnesto | Mip detiling, DirectStorage reads, streaming and graphics preset work |
| [LarpCeption](https://github.com/larpalpatin/LarpCeption), REA; larp-frontier, [cuddlyblanket](https://git.gtahub.st/cuddlyblanket) | Dynamic scheduling and split lighting, scene, water and reflection work |
| mythical; SousaTrashBin; [VGLALALA/vodka-rdna](https://git.gtahub.st/VGLALALA/vodka-rdna) | Reflection pre-pass and idle LDS read rules adapted through intermediate projects |
| [MrEikka/jaxe](https://git.gtahub.st/MrEikka/jaxe), ByBogdy and notgoodatstocks | XeSS frame-generation source and validation fixes |
| [ka1qux/Clancy](https://github.com/ka1qux/clancy-larp), LinkoArts | Translation manifest, output digests, script frame layout and entity-search recovery |
| megafist-dragon, recompdev/tequila, affluentlizard and Zedjones | Local-shadow rules, visibility atlas ideas and filter normalization |
| iws322112, lucasreis1 and [VGLALALA/vodka-rdna](https://git.gtahub.st/VGLALALA/vodka-rdna) | Facial-animation shader work |
| geektechniquestudios and rinsrevenge | Fog-tile bounds fix |
| [Darner](https://git.gtahub.st/TrustNo1/Darner), TrustNo1 and contributors; VIda and ZiZc3 | Input bindings, map and menu hooks, post-processing switches and benchmark baseline; the wait for lit windows far away and the read past Windows' copy of a file, by way of Hustler-ReCity |
| [Community Enhanced larp](https://git.gtahub.st/github/git.larpcity.xyz--larpcity--larp) contributors | Correctness, stability, performance and screen-effect changes |
| [VI-Ultrawide](https://github.com/outcome/VI-Ultrawide), outcome | Ultrawide and variable-resolution support; local notice is in `crates/larp-ultrawide/CREDITS.txt` |
| [Universal MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker), dashdogy | Optional NVIDIA frame-generation unlocker in the older launcher path |
| [OceanDrive](https://git.gtahub.st/github/oceanport.site--SpaYco--OceanDrive), SpaYco and contributors | Pipeline compilation, stall diagnostics, TAAU fallback and NVIDIA profile setup |
| GIMZZY and contributors | Audio crackle fixes, memory and hitch work, GPU overlap and shader passes |
| [dualsense-ps5-parity](https://github.com/Chris346logo/dualsense-ps5-parity), Chris346logo; twinsticks | Controller haptics and speaker work, then Bluetooth, touchpad, light bar and mapping changes |
| lobomfz; [dualsense-companion](https://github.com/vingt-2/dualsense-companion), vingt-2; [SAxense](https://github.com/egormanga/SAxense), egormanga; Nielk1 | Controller light, haptics, Bluetooth audio and trigger-format research |
| DropItLikeItsHot and RicerBoy | Filled-level and culling pipeline work |
| BUZZARDGTA and Obuk0 | The missing wait before lit windows far away: finding it, and the fix |
| MiniXS and Androtim; Boxon and CaullenOmdahl | Descriptor and address tracking, dirty-page tracking and worker scheduling |

## Other adapted projects

| Project | Contribution |
|---|---|
| [recompdev/tequila](https://github.com/recompdev/tequila) | Graphics preset and shadow behavior adapted through the port base; waits before copies over textures and before the exposure's sums, by way of Hustler-ReCity |
| [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser), One and contributors | Renderer and file-reading fixes, some of them carried on from Tequila, Darner and VODKA; the source comments name the origin of each |
| [Coroq](https://git.gtahub.st/InternalEXE/coroq), InternalEXE and contributors | The fix for glass under water, by way of Fidelity |
| [Fidelity](https://git.gtahub.st/808squigg/Fidelity), 808squigg and contributors | Keeping the engine's watchdog alive while pipelines are made, and the source several engine fixes came through |
| ExzoTikStyle and vanya890, after sanleesam | More room for the engine's records of draws, by way of Fidelity |
| [PengVIn](https://git.gtahub.st/joshdude/PengVIn), joshdude and contributors | The steady area in which things near the player are drawn at full detail, by way of Fidelity |
| deebsy, after vMohammad24 | The fix for a race where the engine gives out places for its light and shadow data |
| aqu1nex, Nerr and sov87; Beer | How far reflected light reaches at the finest quality; the engine's switches for full-resolution reflections |
| SASKOMANDO | The camera's full turn between two frames, which motion data needs in fast turns |
| VI-Patch | Earlier source for selected post-processing hooks carried through Darner |
| TriggerEffectGenerator, Nielk1 | DualSense trigger-format reference |

Some of this work is only in the earlier renderer or the launcher, and some came through another project.

## Design ideas

Some ideas for the look of F9, F10 and the launcher came from [Coroq](https://git.gtahub.st/InternalEXE/coroq) by InternalEXE and contributors, among them the glass panels and parts of the VIceH-Marina design. They were drawn and written anew for VIceH. No logo, colors, theme, code or file of Coroq's interface was copied. Coroq's licence covers its code, not its name, logo or visual identity, and VIceH draws its panels in a different way, so making its own was the right fit.

One engine fix does come from Coroq. It is listed under [Other adapted projects](#other-adapted-projects).

## Licence evidence

The current workspace declares GNU GPL version 3 or later in its root manifest and includes the corresponding [LICENSE](../LICENSE). The local tree also carries separate notices for DirectStorage Memory Allocator, NVIDIA NIS, libdeflate, Opus and VI-Ultrawide. Those notices govern the corresponding bundled components.

| Bundled component | Local licence evidence |
|---|---|
| DirectStorage Memory Allocator and included samples | MIT and other notices in `crates/larp-gpu/d3d12ma/NOTICES.txt`, with `LICENSE.txt` |
| NVIDIA Image Scaling | MIT in `crates/larp-gpu/src/nis/LICENSE.txt` |
| libdeflate | MIT in `third-party/libdeflate-1.27/COPYING` |
| Opus | BSD-style terms in `third-party/opus-1.5.2/COPYING` |
| VI-Ultrawide | Credit and source version in `crates/larp-ultrawide/CREDITS.txt`; a separate local licence file is not present |
