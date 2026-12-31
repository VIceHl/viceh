# Diagnostics

These switches are for the PC renderer. Start with the normal log, the build and renderer identity, and the smallest reproducible route or action. Save a timed baseline without extra capture. Then enable only the diagnostics that answer the question.

| Setting | Output and use | Limit |
| --- | --- | --- |
| `VICEH_RING=<file>` | Recent update, task, recording and presentation events around a stall or uneven image. [Ring source](../../crates/hustler-pc/src/engine/viceh_ring.rs) | Bounded history. Absence outside a saved window says little. |
| `VICEH_SEEN=<file>` | CSV of update and camera state, handoff and available display timestamps. [Presentation source](../../crates/hustler-pc/src/render/viceh_seen.rs) | Some timestamps are unavailable. This does not capture vehicle identity or simulation time. |
| `LARP_PC_RENDER_TIMES=1` | GPU timing by dispatch program and draw targets. Use 2 to include draw programs. `LARP_PC_RENDER_TIMES_NAMED` controls how many groups are printed. [Clock source](../../crates/hustler-pc/src/render/clock.rs) | Aggregate costs do not establish resource dependencies or draw order. |
| `VICEH_LATE=<file>` | Tracks requested texture mip levels and when they become resident, including read and upload phases. [Texture diagnostic](../../crates/hustler-pc/src/render/viceh_late_tex.rs) | Active views are not proof of which object used a texture or when the first draw showed it. |
| `VICEH_WHO_READS=1` | Samples CPU accesses to GPU readback pages and records caller locations. [Readback diagnostic](../../crates/hustler-pc/src/render/viceh_reads.rs) | Alters page protections and costs frames. A missing hit does not prove nobody reads the resource. |

Remove the overrides after collecting the evidence. Store raw diagnostic output locally and inspect it for paths and identifiers before sharing it. Use [reporting issues](../reporting-issues.md) for the report and [performance](../performance.md) for scoring.

## Files to collect

| File | What to look for |
| --- | --- |
| `launcher.log` and `launcher.log.1` | Session boundaries, environment and launch selection, preparation progress, exit code and the first Windows or driver error. Use the session boundaries to avoid mixing runs. |
| `crashes.log` in the data folder | Exception type, the closest recorded engine address or operation, and any dispatch and device context available. Match it to the same launch. |
| `frames.csv` from the benchmark | One interval per observed present. Read `pass` and `phase` before comparing intervals. |
| Path passed to `VICEH_RING` | Recent update and worker activity around an irregular frame or stand. Long elapsed time in an event can include a wait. |
| Path passed to `VICEH_SEEN` | Frame handoff and available display times, camera pose and update sequence. Blank display timestamps remain unknown. |
| Path passed to `VICEH_LATE` | Requested and available mip levels, delay and timing for each recorded stage. CPU-side stages and GPU availability are separate. |
| Path passed to `VICEH_GRAPH` | Window of update tasks with thread, function address, start and end. Useful for reconstructing which work was active. It does not capture every dependency. |
| Path passed to `VICEH_READ_LIST` | Each recorded read's elapsed time, bytes and location. Use it to compare storage paths. It does not distinguish disk completion from CPU scheduling. |

All optional captures above default to off. Graph and per-read output add recording work and disk writes. Enable them for a short diagnostic run. GPU timers add timestamp queries and the readback probe changes page protections. The normal launcher and crash logs do not require those switches.

## Reading a frame trace

1. Choose the same `pass`, `phase` and swap chain before comparing builds. Drop the first interval if `frametime_ms` is empty.
2. Use `elapsed_seconds` for route position and `qpc_ticks` with `qpc_hz` for matching other Windows timing captures. Do not align two different runs by raw QPC values.
3. Compute average FPS as 1000 divided by the mean interval in milliseconds. For the 1% low use the mean of the slowest 1%, rounding the count up. Keep the worst intervals and disclose exclusions.
4. Compare visual motion and world content separately. A regular present cadence does not establish regular game updates or a complete picture.

## Reproduce and report

Run a normal baseline, then a short capture on the same route and settings. Write down the build, renderer, driver, output and internal resolutions, storage setup, exact route position, expected result and observed result. Check paths, user details and any unrelated logs before sharing.

| Task | Command or starting point |
| --- | --- |
| PC renderer tests | `cargo test --locked -p hustler-pc --lib -- --test-threads=1`. Some tests measure the memory of the whole PC or need fixed addresses, so none may run beside them. Filter to the behavior affected and confirm the tests actually ran. Hardware-dependent tests need the target adapter. |
| Launcher tests | `.\scripts\check.ps1 -Scope Launcher`. See [verification](testing.md). |

Report missing GPU timestamps, unsupported settings and untested adapters alongside the result.
