# Requirements

## Tested system

Tested on AMD RDNA 4 (RX 9060 XT 16 GB). NVIDIA, Intel and other AMD cards are untested. What this page says about them follows from what the source asks for.

| Part | Tested |
| --- | --- |
| Windows | Windows 11, 64-bit |
| Processor | AMD Ryzen 5 5500X3D |
| Graphics card | AMD Radeon RX 9060 XT, 16 GB, driver 26.12.1 |
| Memory | 32 GB |
| Resizable BAR | On |

## The game

Your own installed copy, in the one version VIceH knows. It compares the program's hash and refuses any other version.

## What the graphics card needs

VIceH checks the card at start. If something is missing, it stops and names it. It needs all of these:

- hardware ray tracing (DXR 1.1) and mesh shaders
- Shader Model 6.6
- resource binding tier 3 and tiled resources tier 2
- enhanced barriers
- GPU upload heaps, which need Resizable BAR. [How to turn it on](getting-started.md#1-check-the-pc).

| Cards | State |
| --- | --- |
| Radeon RX 9060 XT | Tested |
| Radeon RX 6000 and newer, GeForce RTX 20 and newer, Intel Arc | Have ray tracing and mesh shaders. Untested. The driver has to offer the other items too. |
| Radeon RX 5000 and older, GeForce GTX | Will not start: no hardware ray tracing or no mesh shaders. |

The source has corrections for NVIDIA drivers. They are untested in this version.

## Processor

64-bit x86. Windows on Arm is not supported. The least a processor needs for smooth play is not known.

## Memory and disk

The least memory VIceH runs with is not known. On the [tested system](#tested-system), in 45 minutes at 2560×1440 with default settings, the process kept 7 to 14 GB in memory. It had about 27 GB of commit, which is memory reserved from Windows, used or not. Commit reached that level after about 10 minutes and stayed there.

With less than 32 GB of RAM, Windows needs a page file to cover that. Leave its size to Windows, which is the default setting.

On disk, beside the game, VIceH took this much on the [tested system](#tested-system) with `0.9.2-vh.1-rc1`:

| Part | Size |
| --- | --- |
| VIceH, unpacked | 0.24 GB |
| What preparation makes | 2.7 GB. The largest parts are the shader pack (1.08 GB) and the translated programs kept for the next preparation (1.1 GB) |
| Compiled pipelines | 0.11 GB |
| Unpacked textures | Grows while you play, up to 20 GB. The [Texture cache on disk](settings.md#detail-textures-and-effects) setting changes this or turns it off |
| The graphics driver's own cache | Not measured |

All of it but the unpacked folder goes to the Windows drive unless you choose other folders before you prepare: about 3 GB at first, up to about 23 GB with the textures, and the driver's cache on top. [Where the files are](getting-started.md#where-the-files-are) says how to change that.

An NVMe drive is recommended for the game, because the world is read while you drive.

## Windows

The game and the AMD and Intel libraries need the [Microsoft Visual C++ runtime (x64)](https://aka.ms/vc14/vc_redist.x64.exe). Windows 10 is untested.

## Linux

**Not tested.** The PC renderer does not support Linux. The scripts in [linux](../linux/README.md) start the earlier renderer of the port base, and VIceH was not tested with them either.
