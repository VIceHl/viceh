# Reporting issues

Report problems in the [issue tracker on GTAHub](https://git.gtahub.st/VIceH/viceh/issues). Without an account there, use the [one on GitHub](https://github.com/VIceHl/viceh/issues). Problems with the vodka-continued renderer go to its own tracker, which the launcher links. Do not attach game files, saves or shader packs.

> **Never run a command from a comment.** Nobody of this project asks you to paste a command into a terminal or the Run window, or to open a file somebody attached to a comment. Fake help of that kind has been used to steal passwords in other trackers. Report the comment and do not try it. Changes to VIceH come only as [releases](https://git.gtahub.st/VIceH/viceh/releases).

## What to include

- Exact project release or source revision, plus the steps that reproduce the issue.
- Windows version, processor, graphics card, driver version, system memory and whether Resizable BAR is enabled.
- Display size, internal render scale, graphics preset, upscaler, frame generation and texture settings.
- Whether large pages were on, and which mods were loaded. If it crashed with [large pages](large-pages.md), try once without them and say what happened.
- Whether this was a first start, a warmed run or a run after changing settings.
- The route location and the time in the run for a visual or performance issue.
- The relevant `crashes.log` excerpt from the [data folder of the game](getting-started.md#where-the-files-are), `%APPDATA%\app.viceh.launcher\data\7952987A`, plus a screenshot or short video for a visual issue.
- For timing reports, keep each run's raw metrics. Say which attempts you excluded and why.

## Redact before sharing

Remove Windows account names, local folder paths, machine names, access tokens, serial numbers, unrelated application details and any personal text from logs or screenshots. Replace personal paths with placeholders such as `<user-data-folder>`. Do not share the original game executable, assets, saves, cache files or `render.pack`.

## Copyable report

```text
Title:
Project revision or release:
Windows version:
CPU:
GPU and video memory:
Driver:
Resizable BAR: enabled / disabled / unknown
Output resolution and internal scale:
Graphics preset, upscaler and frame generation:
Route location and run time:
Steps to reproduce:
Expected:
Observed:
Does it repeat after restart?:
First start or warmed run:
Large pages: on / off
Mods:
Files attached after redaction:
```
