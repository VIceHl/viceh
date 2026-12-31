# Making render.pack

> This is an older way to make a pack from the cache of the earlier renderer. VIceH does not use it: [`hustler prepare`](../../docs/engineering/shader-pack.md) makes the pack from the game's files.

`render.pack` and `render.pipelines` come from the player's own game. They are game content: do not commit or publish them.

This is a working draft, not a finished command. It was used with VODKA v0.9.2 on an RX 9060 XT.

## Needs

- A VODKA cache of the same game build. `pipelines/created-shaders.bin` has the game's shader containers, `pipelines/created-pipelines.bin` the pipelines.
- The sources of VODKA v0.9.2 with `translator-v0.9.2.patch`. The patch adds `link_key` and, on Radeon, a check before a typed buffer is read through a computed heap index.
- VODKA's `shaders/replace` for the `.views` and `.interface` files, and its compiled `shader-replace` folder for the programs that trace rays.

## Steps

1. Put `packer` into the v0.9.2 workspace as a member, with only `larp-shader` and `larp-tracy` beside it, and build it with `--features v092`. The path of `main.rs` in its `Cargo.toml` has to fit.
2. `python merge.py <VODKA cache>/pipelines <renderer cache>/pipelines/pc <out>`. The renderer writes programs that the pack lacks into `programs-wanted.bin`. Without this step a program of the SDR output was missing, and the world was black.
3. `packer <out>/shaders.bin <out>/render.pipelines <shaders/replace> <shader-replace> <out>/render.pack`. It takes about 5 minutes with 8 threads and 2.5 GB of memory.
4. `checker <pack> <list> <graphics> <compute>` reads the pack with the renderer's own reader and makes a sample of pipelines on the card.
5. Start the renderer once with `LARP_PC_RENDER_COMPILE=8`.

The card is set to RDNA 4 in `packer`. Other cards need their own values in the first lines of `main`.

## Hand-written programs

The programs that trace rays are replaced by compiled HLSL from VODKA. That HLSL is written against the plain binding interface, so the packer translates their containers with `emit::with_promote_cbvs_disabled`. With the promoted interface 53 of them got wrong or missing user data words, and the device was lost as soon as the world began.

## Missing

- `aeb93e0888250bd3` is left out when its compiled replacement is not there.
- The entries that hand-written programs take as view numbers (`slot_views`). Reflections can read zeros without them.
- VODKA's other replacement programs, which do not trace rays.
