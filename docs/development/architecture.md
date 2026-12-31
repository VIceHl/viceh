# Where a change belongs

First find out which program shows the problem: the launcher, the preparation, or the game. They are separate processes with separate logs.

| Concern | Start here | Look at as well |
| --- | --- | --- |
| Launcher page | [launcher/src](../../launcher/src) | Every file in `locales`, focus and keyboard |
| Launcher backend | [launcher/src-tauri/src](../../launcher/src-tauri/src) | What it passes to the game: [process/environment.rs](../../launcher/src-tauri/src/process/environment.rs) |
| Making the program, preparation | [apps/game/src](../../apps/game/src), [hustler-prepare](../../crates/hustler-prepare/src) | Going on after a stop, a full disk, a refused game version |
| Shader translation | [larp-shader](../../crates/larp-shader/src), [larp-shader-rays](../../crates/larp-shader-rays/src) | Both translators when a rule is about a register or a table. Say how many programs change. |
| Recording, resources, pipelines | [hustler-pc/src/render](../../crates/hustler-pc/src/render) | Order of accesses, lifetime until the fence, a pipeline that is not there yet |
| The engine's threads | [hustler-pc/src/engine](../../crates/hustler-pc/src/engine) | A name in [viceh_trial.rs](../../crates/hustler-pc/src/engine/viceh_trial.rs), so that it can be switched and compared |
| Files, memory, saves, windows | [hustler-pc/src/system](../../crates/hustler-pc/src/system) | Shutdown, a slow or full disk |
| Mouse, keyboard, controller | [hustler-input](../../crates/hustler-input/src) | Prompts, held keys, loss of focus, black bars |
| Sound | [hustler-sound](../../crates/hustler-sound/src) | A device that goes away |
| F9 and F10 | [hustler-pc/src/panels](../../crates/hustler-pc/src/panels), tables in [larp-hle](../../crates/larp-hle/src/settings/menu/catalog.rs) | Live or at the next start, the file `settings.ini` |

A setting can come from the launcher, from `settings.ini` or from an environment variable, and the variable wins. Follow it from where it is set to where it is read before changing either end.
