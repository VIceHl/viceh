# The launcher

What is new or not obvious in it. For the way from the download to the first play, see [getting started](getting-started.md).

<!-- contents -->
**Contents**

- [First start](#first-start)
- [Libraries](#libraries)
- [Play](#play)
- [Preparation](#preparation)
- [Shader source](#shader-source)
- [Two renderers](#two-renderers)
- [Two kinds of updates](#two-kinds-of-updates)
- [Settings](#settings)
- [Saves](#saves)
- [Mods](#mods)
- [System](#system)
- [When something goes wrong](#when-something-goes-wrong)
- [Languages](#languages)
<!-- /contents -->

## First start

![The first start with its five steps](images/launcher/first-start.png)

Five steps: the game's folder, the VIceH core, saves, [libraries](#libraries), preparation. The core comes with the download and is found by itself. Saves from an earlier port can be imported, and the originals stay. **Skip** goes on without them. The last step then offers **Prepare** and **Later**. With **Later**, the preparation runs before the first play. **Prepare & play** at the lower right works as soon as the first two steps are done.

Below the steps, **Add to Start menu** lets Windows search find VIceH, which is otherwise only a folder you unpacked. Nothing is added without that click, and it can be turned on or off later under **Settings**, **Launcher**. There is one entry for all copies of VIceH: a second copy leaves it alone, says which copy it starts, and takes it over when you turn the switch on.

## Libraries

![The Libraries page with a file of each maker](images/launcher/libraries.png)

The game needs files that other companies make. They are not in the VIceH download. **Get libraries** fetches them, and nothing is fetched before you click it.

| Library | Maker | Needed | Official page |
| --- | --- | --- | --- |
| Direct3D 12 Agility SDK 1.620.2 | Microsoft | Yes, the game does not start without it | [NuGet](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2) |
| FidelityFX (FSR) 2.4.0 | AMD | No, FSR is then missing in F10 | [GitHub](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin) |
| XeSS 3.0.2, with XeSS frame generation and XeLL | Intel | No, XeSS is then missing in F10 | [GitHub](https://github.com/intel/xess/releases/tag/v3.0.2) |

If another port on your PC has exactly the same file, the launcher copies that one and downloads nothing. The other port's file stays as it is.

**The page** shows each file with its version, maker, licence and SHA-256. A click on the SHA-256 copies it. The arrow icon opens the official page.

**Check a file yourself.** VIceH recorded each SHA-256 from the file on the linked page. The makers do not always publish one. To compare:

```powershell
Get-FileHash .\D3D12Core.dll -Algorithm SHA256
```

Windows also shows who signed a file: right-click it, **Properties**, **Digital Signatures**. The launcher checks the SHA-256 and does not check the signature.

**Automatic.** After the first **Get libraries**, two switches appear. One fetches what is missing before you play. The other updates, only to the version this release of VIceH was tested with. The launcher says when it fetched something.

**Without internet.** Download the files on another PC from the linked pages, put them into one folder and choose **From a folder…**. The packages from NuGet and GitHub can stay packed.

**Your own DLL.** The menu of each library has **Use your own**. VIceH cannot check such a file. It can crash the game or do harm, so use only files you trust. The page marks it for as long as it is in use, updates leave it alone, and a problem report names it with its SHA-256, without its folder. **Use the original** brings the maker's file back.

## Play

![The Play page when everything is ready](images/launcher/play.png)

The page shows what a click on **Play** starts: the graphics preset with the upscaler and resolution, and where the shaders come from. The arrow beside **Play** has the other ways to start, such as preparing without playing.

While the game runs, the button says **Stop game**. It asks the game to close. Only if the game does not, the launcher offers to end it by force, which can lose progress since the last save.

## Preparation

![A preparation that is running, with its step and its bar](images/launcher/preparing.png)

VIceH makes the game's program and shaders ready for your card in six steps. It says which one runs. Two of them are long, and they share one bar.

- You can stop at any time. The next preparation goes on with what is there.
- It runs again after a new version, graphics card or driver.
- **Play when done** starts the game at the end.

## Shader source

![The choice of the shader source on the Play page](images/launcher/shader-source.png)

Leave this on **Your game files**. The other choices are for a wrong picture, or for a preparation that fails.

| Choice | What it does |
| --- | --- |
| An installed vodka-continued build | Takes programs from that build. Shown when there is one. |
| Choose a folder | The same, from a folder you name |
| Ray tracing only (standard) | Only ray tracing programs come from there |
| Everything that fits | Also tries the others. Programs not yet seen working with VIceH are marked experimental. |

The last two show only while the source is not your game files.

**Make again** builds the pack from the chosen source. [What is taken from it](engineering/shader-pack.md#another-source-of-programs).

## Two renderers

![Renderer and version in the launcher's settings](images/launcher/renderer-version.png)

**Settings > Launcher > Renderer and version** chooses between two:

- the PC renderer, which is part of VIceH and the default;
- Vodka Continued, which is another project. The launcher downloads it when you choose it. Its problems go to its own tracker.

Each has its own folder, its own settings and **its own saves**. Progress made in one does not show in the other.

## Two kinds of updates

![The menu at the lower left with the launcher's version](images/launcher/updates.png)

The lower left names the build you play. A click there opens **Check for updates** and **Other versions**.

When there is a new version, a notice says so, with one line about what changes:

- **Update** opens a choice. **Launcher and game** brings both, and the game is prepared again before you play. **Launcher only** leaves the game build as it is.
- **Later** hides the notice until the launcher starts again.
- **Skip this version** hides it for that version. The next one is shown.

Nothing is downloaded or changed before you click, and playing never waits for an update. Your saves and settings stay.

The build you had stays too. If the new one is worse for you, open **Settings**, **Launcher**, **Renderer and version** and click **Go back to**. That needs no download. **Other versions** goes back to an older launcher and leaves the game build alone.

If you chose Vodka Continued, an update changes only the launcher.

Under **Settings**, **Launcher**, **Updates** you choose what you are told: all versions, finished versions only, or never. **Check for updates** works with each of them. A skipped version is listed there and can be shown again.

Advice under **System** that you do not want to follow has **Do not show again**. **Show hidden notices again** in the same **Updates** group brings it back. Errors, and what the game needs to run, cannot be hidden.

## Settings

A change here counts from the next start of the game. In the game, F10 changes most settings while you play. If the lighting looks wrong after a new upscaling mode, restart the game. [Settings](settings.md) explains each one.

**Graphics** has the preset, upscaling, frame generation, detail and effects. Every preset except **Default** chooses FSR and turns on [frame generation](settings.md#graphics) at 2x.

![The Graphics settings](images/launcher/settings-graphics.png)

**Display** has the screen mode, resolution, frame rate limit, brightness and the panels shown over the game.

![The Display settings](images/launcher/settings-display.png)

**Controls** has the mouse, the keys and the controller. Bindings are saved in VIceH's data folder, not in the game's.

![The Controls settings](images/launcher/settings-controls.png)

![The key bindings](images/launcher/controls.png)

**Game** has the game's language, the camera, fixes and the content you own.

![The Game settings](images/launcher/settings-game.png)

**Launcher** has the language, the theme, the [design and look](settings.md#the-look), the renderer and what the launcher does while you play. **Developer mode** adds logs and the benchmark. Nobody needs it to play.

![The Launcher settings](images/launcher/settings-launcher.png)

The VIceH-Marina design puts the pages at the side:

![The Play page in the VIceH-Marina design](images/launcher/marina-play.png)

![The Graphics settings in the VIceH-Marina design with the Sunrise theme](images/launcher/marina-sunrise.png)

**Launcher > Folders** shows where saves, settings and cache are. [What each folder holds](getting-started.md#where-the-files-are).

![The folders in use](images/launcher/folders.png)

**Advanced** is for finding faults and rarely needs a change. **Large memory pages** does nothing without a helper that the release does not carry. [Read this before you build and install it](large-pages.md).

![The Advanced settings](images/launcher/settings-advanced.png)

## Saves

![The Saves page with backups and other save folders](images/launcher/saves.png)

The page shows the folder in use, backups, and other save folders on the PC. The launcher makes a backup before every import and update.

If your progress seems to be gone, look under **Other save folders** first. The saves are often in another folder, and **Use this folder** switches to it. An import works only while the folder in use has no saves.

## Mods

![The Mods page](images/launcher/mods.png)

The page lists your mods and keeps profiles, which are sets of mods to switch between. A new profile starts with every mod off. If the game crashes or a key does two things, see [known issues](known-issues.md).

## System

![The System page with the checks of the PC](images/launcher/system.png)

The page checks the PC, names what needs a fix and has the [libraries](#libraries).

## When something goes wrong

![A report, shown before it is saved](images/launcher/report.png)

After a crash, the launcher shows a possible cause and offers **Play once with crash details**. **Make a report** is on the **System** page. You see what is in the report before it is saved, and nothing is sent. [Reporting issues](reporting-issues.md) says what to do with it.

## Languages

The launcher starts in the language of Windows if it has it, and **Settings > Launcher > Language** changes it.

English, Arabic, Brazilian Portuguese, Chinese (simplified), Chinese (traditional), French, German, Italian, Japanese, Korean, Polish, Russian, Spanish, Turkish and Vietnamese.

![The Play page in Brazilian Portuguese](images/launcher/pt-br-play.png)

![The settings in Brazilian Portuguese](images/launcher/pt-br-settings.png)

![The Saves page in Brazilian Portuguese](images/launcher/pt-br-saves.png)

Corrections and new languages are welcome, each as a pull request of its own. The texts are in [launcher/src/locales](../launcher/src/locales).
