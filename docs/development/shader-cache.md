# Shader preparation and cache reuse

> This page is about the earlier renderer of the port base (`apps/larp`), not about the PC renderer of VIceH.

Treat three caches separately.

| Layer | What can change it | Evidence |
| --- | --- | --- |
| CPU translation | [Translation key](../../crates/larp-gpu/src/shader_cache.rs), hashed source including shader_cache.rs itself, settings and program rules | Prepared shader hits and misses, program keys and DXIL digests |
| Driver pipeline blobs | [Pipeline description and compiled code](../../crates/larp-gpu/src/pipeline/blobs.rs), adapter and driver compatibility | Successful loads, cache refusals and fresh creations |
| Startup manifest | [Manifest identity](../../crates/larp-gpu/src/pipeline/manifest.rs), including executable hash, settings, replacements and adapter bucket | Manifest load, skipped entries and startup timings on a repeat start |

A binary rebuild can change the manifest while preserving driver blobs. Never promise zero recompilation from the list of touched directories. Keep compatible data. Do not clear the player's cache to simulate a cold start.

## Changing one shader

A bug in one shader is fixed in that shader. The cost for players is small, so it is no reason to postpone the fix.

- A file in `shaders/replace/` changes only the program it names. Everything else stays as it was.
- A change in `crates/larp-shader` needs the translation table regenerated with `shader-manifest` before a release. With a current table, players rebuild only the programs whose output changed.
- Report how many programs change for each vendor. A change that alters most of them means a long preparation for every player and needs the maintainer's approval first.

## Before requesting a human playtest

Use the deployed package and the same adapter, working directory, shader replacements, configuration and cache path as the launcher's [child process](../../launcher/src-tauri/src/process.rs). Use the normal launcher save and cache for local handoff. Check disk space and ensure the player is idle.

```powershell
hustler prepare --game "<game folder>" --out "<output folder>"
```

`hustler prepare` has no mode option. It reads the game's executable and shader archive, translates the programs in the pipeline table, and writes `render.pack`. Capture both output streams. Check the exit code, the program count and the failures in the report. A successful command that writes zero programs cannot prove preparation.


Verify a real embedded output-key hit and a forced source fallback in both Full and Play. Confirm signature, settings, source and host eligibility including on 8 GB devices. Table presence alone cannot establish reuse.
