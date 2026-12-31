# Shader pack

The renderer needs its GPU programs in a form its own code reads. `hustler prepare` builds them on your PC from the game's files, and the result is one file, `render.pack`.

## What the pack holds

Each entry holds one program's code and the table that binds it to the game's resources. The code and the table come from the same translation, so the renderer never pairs one result's code with another result's bindings. The file starts with the text `HUSTLER2`, and its header stores the number of programs.

## How it is built

1. Preparation hashes your game executable and accepts it only if it matches the configured build. A different build is refused.
2. It reads the shader containers from the game's shader archive and executable. Identical containers are kept once, by content hash.
3. It reads the [pipeline list](pipeline-list.md) that `hustler.exe` was built with and passes over pipelines whose programs your copy does not have. Without a usable list, preparation opens the game by itself to record the pipelines, and nobody has to play. The game shows no picture in that run. A small window over it says so and counts the pipelines found. Closing that window stops the preparation, and the next one goes on from there. This run ends at the game's menu, so it does not see the pipelines of the open world. The launcher then says that the list is not complete. The missing ones are recorded while you play, and the next preparation adds them. The result is saved as `render.pipelines`, beside the pack.
4. It translates every vertex, pixel, compute and mesh program found in step 2, whether a pipeline names it or not. The first translator is tried first. If its binding rows do not match the program's declarations, the second translator is tried. Its result is used only if its rows match.
5. It writes `render.pack` and compares it with the programs of the game. If one is missing and nothing says why, this step fails and leaves no pack. A program that keeps the translator busy for two minutes is left out, and the rest goes on. Programs that could not be translated are counted in the report, and the launcher shows that number.
6. It compiles the listed pipelines on your graphics card, so that less of this work is left for play. This step does not run the game. The option `--without-title-runs` skips it.

Without `--shaders-from`, preparation uses only the game files and the translators. It does not read the hand-written replacement files in the source. Those were made for an earlier renderer, and the current build leaves them out.

## Another source of programs

`hustler prepare --shaders-from <folder>` can also take programs from an installed [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) build. The folder is never used as a whole. A program is taken only if its code matches its tables and the graphics card compiles it. Otherwise the one made from your game files stays.

- Only ray tracing programs are taken by default. `--shaders-use everything` also tries the other compute programs.
- A list in the source names programs that compiled and still drew a wrong picture. Those are never taken. Programs not on the list count as experimental.
- `--only` and `--not` take or leave out single programs by hash, to narrow down a fault.
- `render.pack.source.json` names the source and counts what came from it.
- Going back to your game files reuses what was already made for them.

The file formats and binding rules follow vodka-continued's [shader replacement code](https://git.gtahub.st/ClemEsBot1/vodka-continued/src/tag/vodka-continued-1.1.3/crates/larp-gpu/src/shader_replace.rs).

## Compared with other ports

Ports read the game's files on the player's PC, and VIceH is no different in that. The difference is narrow. [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) (at `97886f9d`) and [Tequila](https://git.gtahub.st/github/recompdev--tequila) (at `dc9231d5`) also keep HLSL files in `shaders/replace`. 75 of those stand for programs of the game: 71 are translations of them, and for 4 the origin is not clear. This repository does not have these 75 files. The PC renderer gets those programs like all others, from the translation on your PC. The HLSL files that are in [shaders/replace](../../shaders/replace/README.md) here belong to the earlier renderer.

## What is checked

- Every shader register that a program declares needs one binding row, and every row needs one declared register. If the first translator's rows fail this check, the second translator is tried. If neither passes, the first result is still written and the failure is recorded in the report.
- The pack reader refuses an entry it cannot parse, and refuses binding data whose shader stage does not match the entry's stage.

## What is not checked

- A pipeline that compiles can still draw the wrong picture. Compiling shows that the driver accepts the program. Only play shows whether the picture is right.
- The number of programs and failures depends on the PC and the game build. Use the counts in your own preparation report, not a figure from this page.

## If the picture is wrong

Attach the diagnostic report to an issue, and say whether the fault appears from the first frame or only in some scenes. Add the program count and the failures that preparation showed. For how this renderer differs from the base it comes from, see [changes](../changes.md).
