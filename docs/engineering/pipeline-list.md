# Pipeline list

`apps/game/pipelines.list.z` names the graphics pipelines that one build of the game creates. With it, preparation can have your graphics driver compile those pipelines before play, without opening the game first. The list does not decide what is in the [shader pack](shader-pack.md): the pack has every program of your copy of the game either way. The list holds identification codes and pipeline states. It has no shader code and no game files. It is recorded with a renderer that writes down what the game asks Direct3D for.

## What it holds

The file is a zlib stream behind the text `VICPSLZ1` and the unpacked length. Unpacked, it starts with a header: the text `VICPSLS1`, the BLAKE3 hash of the game executable it was recorded with, the version of the list, and the BLAKE3 hash of everything after the header. One record follows for each pipeline.

| Part of a record | Content |
| --- | --- |
| Programs | One or two shader programs: the stage (vertex, pixel, compute or mesh) and an 8-byte hash of the program |
| Direct3D settings | Numbers for blending, rasterizer, depth and stencil, topology, target formats, sample count and sample mask |
| Vertex inputs | Usual Direct3D names such as `POSITION` or `TEXCOORD`, each with its format and position |

## What it does not hold

- Program code. A record has the hash of a program, and preparation looks that hash up in your copy of the game.
- Root signatures. The renderer uses its own.
- Other names than the usual ones for vertex inputs. A pipeline with any other name is left out.

These rules are in code. `crates/hustler-prepare/src/list.rs` checks every byte of a record against the range of that field, which is Direct3D's plus the two extra shapes the console draws, rectangles and quads. It sets unused bytes to zero. A record that does not fit is left out when the list is made. When preparation reads the list, one record that does not fit is enough to refuse the whole file.

## Where it lies

In the source, as `apps/game/pipelines.list.z`. `apps/game/build.rs` builds it into `hustler.exe`, and preparation reads it from there. The release archive and a build from source therefore have the same list, and there is no separate file to fetch. `scripts/package-viceh.py` refuses a `hustler.exe` that was not built with the list of its commit.

A source without that file builds as well. Preparation then works as described under [Without it](#without-it).

## Make the file

The list changes when the game gets a new version or the format changes. Play the new version, prepare again, and make the file from the `render.pipelines` beside your pack:

```powershell
target\release\hustler.exe pipeline-list <render.pipelines> --out apps\game\pipelines.list.z --version <number>
```

The command prints how many records it took and why it left others out. `--show 20` prints 20 records in words. Build `hustler.exe` again afterwards.

## Without it

Preparation opens the game once without a picture, records the pipelines on your PC and closes the game. That covers the game up to its menu. Pipelines of the open world are compiled when they first appear, which can cause stutter, until you prepare again after playing. It does the same when the list is damaged or belongs to another build of the game. The result stays in the `cache` folder beside the pack, so a later preparation goes on from it.
