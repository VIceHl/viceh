# Documentation

## For players

- [Getting started](getting-started.md): from the download to the first play
- [The launcher](launcher.md): its screens, and what is not obvious in them
- [Requirements](requirements.md): what the PC needs, and what was tested
- [Settings](settings.md): every option of F10, with its default
- [Known issues](known-issues.md): what goes wrong and what helps
- [Reporting issues](reporting-issues.md): what a useful report has in it
- [Performance](performance.md): how it is measured, and what to lower
- [What VIceH touches](what-it-touches.md): files, processes, network, and how to undo each
- [Large pages](large-pages.md): an optional helper, off by default, and who should not install it

## For developers

- [Building](building.md): tools, commands, the package
- [Architecture](architecture.md): from start to a frame, and where to look
- [Changes](changes.md): what VIceH does differently, how, and in which file
- [Where a change belongs](development/architecture.md)
- [Testing](development/testing.md), [diagnostics](development/diagnostics.md), [measuring a change](development/performance.md)
- [Shader pack](engineering/shader-pack.md) and [pipeline list](engineering/pipeline-list.md): what preparation makes, and how it is checked
- [Renderer notes](PC_RENDER.md) and [system notes](PC_SYSTEM.md): long and detailed, referred to by the source
- [Credits and licences](credits.md)

## About the earlier renderer

The repository still has the renderer of the port base. These pages are about that one, not about the PC renderer: [shader cache](development/shader-cache.md), [descriptor replay](cpu-replay.md), [GPU replay](gpu-replay.md), [Frame Warp](frame-warp.md), [replacement shaders](../shaders/replace/README.md), [an older packer](../tools/render-pack/README.md) and [Linux](../linux/README.md) (not tested).
