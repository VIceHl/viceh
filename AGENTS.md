# Working in this repository

For coding agents, and a short map for people. [CONTRIBUTING.md](CONTRIBUTING.md) has the rules for a pull request.

<!-- contents -->
**Contents**

- [Scope](#scope)
- [Where to begin](#where-to-begin)
- [Which code is which](#which-code-is-which)
- [Commands](#commands)
- [Before a pull request](#before-a-pull-request)
- [Limits](#limits)
<!-- /contents -->

## Scope

- This file is for the VIceH project and its workspace only. It replaces neither the `AGENTS.md` of another project nor the user's own global one.
- Look at the PC first: graphics card, driver, processor, memory, drives, and what the operating system can do. The person may be a player, a tester or a developer. Do not carry a result from other hardware over to theirs.
- What is known about other ports and forks, from context or memory, can help and can save a known mistake. Check it against the source here before you use it.
- Never change, damage or duplicate the workspaces, projects or caches of other ports. Read them only when the task needs it.
- Folders on the PC that have nothing to do with ports or this game are not part of the project. Leave them alone.

## Where to begin

| The person | Begin with |
| --- | --- |
| plays and does not code | [Getting started](docs/getting-started.md), [the launcher](docs/launcher.md), then [known issues](docs/known-issues.md). Explain in plain words, and change settings in the launcher or F10, not in the source. |
| tests | [Requirements](docs/requirements.md), [reporting issues](docs/reporting-issues.md), [measuring](docs/performance.md) |
| develops | [Building](docs/building.md), [architecture](docs/architecture.md), [testing](docs/development/testing.md) |

| The task | Read | Then open |
| --- | --- | --- |
| Renderer | [Architecture](docs/architecture.md), [changes](docs/changes.md), the part of [PC_RENDER.md](docs/PC_RENDER.md) that names the file | `crates/hustler-pc/src/render` |
| Engine threads, files, memory | [Changes](docs/changes.md), [PC_SYSTEM.md](docs/PC_SYSTEM.md) | `crates/hustler-pc/src/engine`, `crates/hustler-pc/src/system` |
| Shaders and preparation | [Shader pack](docs/engineering/shader-pack.md), [pipeline list](docs/engineering/pipeline-list.md) | `apps/game/src/prepare.rs`, `crates/hustler-prepare` |
| Launcher | [The launcher](docs/launcher.md) | `launcher/src/pages`, `launcher/src-tauri/src` |
| Large pages helper | [Large pages](docs/large-pages.md) | `apps/pages/src/main.rs` |
| A stall, a crash, a wrong picture | [Diagnostics](docs/development/diagnostics.md), [known issues](docs/known-issues.md) | The log, before the source |
| Docs | [The index](docs/README.md) | The one page that owns the subject. Other pages link to it. |

## Which code is which

| Path | What it is |
| --- | --- |
| `apps/game` | `hustler.exe` (makes the program, prepares) and `hustler_game.dll` (what the made program runs) |
| `crates/hustler-pc` | The renderer (`src/render`), the engine's threads (`src/engine`), the system layer (`src/system`), F9 and F10 (`src/panels`) |
| `crates/hustler-prepare`, `crates/larp-shader`, `crates/larp-shader-rays` | Preparation, first and second shader translator |
| `crates/hustler-input`, `crates/hustler-sound`, `crates/hustler-upscale` | Input, sound, FSR and XeSS |
| `launcher` | Page in TypeScript (`src`), backend in Rust with Tauri (`src-tauri`) |
| `apps/larp`, `crates/larp-gpu`, `crates/larp-hle` | The earlier renderer of the port base. A change for the PC renderer does not belong here, but `larp-hle` still supplies the F10 tables. |

[Architecture](docs/architecture.md) follows a frame through these. `docs/PC_RENDER.md` and `docs/PC_SYSTEM.md` are detailed notes that the source refers to.

## Commands

Windows, PowerShell, from the root. The toolchain is pinned in `rust-toolchain.toml`.

```powershell
cargo build --release -p hustler-game
cargo test --locked -p hustler-prepare -p hustler-input -p hustler-game
cargo test --locked -p hustler-pc --lib <filter> -- --test-threads=1
.\scripts\check.ps1 -Scope Launcher
python -m unittest discover -s scripts/tests -p "test_package_viceh.py"
```

`cargo fmt` uses `rustfmt.toml`. [Building](docs/building.md) and [testing](docs/development/testing.md) have the rest.

## Before a pull request

Open one only when the person asked for it.

1. Run the [checks that fit the change](docs/development/testing.md#before-a-pull-request) on this PC. Do not count on the forge to run them.
2. Fill in the [template](.github/pull_request_template.md). List what you ran with its result, and what nobody tried.
3. End with the [AI disclosure](CONTRIBUTING.md#ai-disclosure). Name the model and the tool as they report themselves, with other agents that wrote code. Do not guess a name.
4. Write **human verification** only for what the person told you they did. Your own runs are automated tests.
5. Save the text to a file outside the repository and run `python scripts/check_pr.py <file>`.

The disclosure belongs in the text of the pull request, not in commit messages or code.

## Limits

- Do not start the game, prepare or run a benchmark unless the person asked for it. A test run can last long, and it takes the whole PC.
- Never commit, attach or upload anything from the game: the program, `render.pack`, `render.pipelines`, saves, dumps. `scripts/package-viceh.py` refuses such files. Keep that check.
- Never write to the player's game folder or saves.
- `apps/game/pipelines.list.z` is made by `hustler pipeline-list`. Do not edit it or make one up.
- New text a player sees goes into every file of `launcher/src/locales`, and into the panels' tables when it is shown in the game.
- Code from other projects keeps its notices, and its authors stand in [credits](docs/credits.md).
- Say what you ran and what you did not. A test that passed without a graphics card says nothing about the picture. A speed needs the [method](docs/performance.md).
