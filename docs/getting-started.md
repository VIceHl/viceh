# Getting started

These steps are for the first release candidate, `0.9.2-vh.1-rc1`, from the [releases page](https://git.gtahub.st/VIceH/viceh/releases). They also hold for a package you [build yourself](building.md#package-the-pc-renderer).

## 1. Check the PC

Look through the [requirements](requirements.md). VIceH does not start without Resizable BAR, which lets the processor reach all of the graphics card's memory. AMD calls it Smart Access Memory.

1. Read the Resizable BAR line in [GPU-Z](https://www.techpowerup.com/gpuz/). If it says Enabled, go on.
2. If not, open the PC's firmware settings (BIOS or UEFI) and turn on Above 4G Decoding and Resizable BAR. The names and places differ by motherboard, so look in its manual.
3. Start Windows and look again.

Some older boards and processors do not offer it.

Install the [Microsoft Visual C++ runtime (x64)](https://aka.ms/vc14/vc_redist.x64.exe) if Windows does not have it. Preparation says so if it is missing.

## 2. Unpack

Compare the SHA-256 of the archive with the one in the release description:

```powershell
Get-FileHash .\viceh-0.9.2-vh.1-rc1-windows-x64.zip -Algorithm SHA256
```

Unpack it into a new folder where your account may write, not into the game's folder and not under `Program Files`.

## 3. Choose the game

Start `viceh-launcher.exe`. [The launcher](launcher.md) explains its screens. At the first start it looks for the game and shows what it found. If that is wrong, choose the folder where the game is installed. You can also take over saves from an earlier port here. The originals stay.

Then click **Get libraries**. The game needs files from Microsoft, AMD and Intel, up to about 200 MB, and they are not in the VIceH download. The launcher fetches them from the makers' official pages and checks each one. [Libraries](launcher.md#libraries) has the list, and the way without internet.

## 4. Prepare

Press **Prepare**. The launcher then

1. makes the Windows program from your copy,
2. translates the game's shaders into `render.pack`,
3. lets your graphics driver compile the listed pipelines.

A shader is a small program that runs on the graphics card. A pipeline is a set of shaders with its settings, in the form your card needs. Making them now means fewer pauses while you play.

The first time took about 17 minutes on the [tested system](requirements.md#tested-system), of which the driver needed about 12. A slower processor takes longer. Preparation keeps the processor busy and is done once for each version, graphics card and driver. If you stop it, the next preparation goes on with what is there. [Shader pack](engineering/shader-pack.md) explains each step.

## 5. Play

Press **Play**. A small window shows what is still loading before the first picture. In the game, F10 opens the [settings](settings.md) and F9 shows frame times.

## If something fails

- The launcher names what is missing or refused. [Known issues](known-issues.md) has the common cases.
- If shader preparation fails, ray tracing programs can come from an installed [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) build instead. The Play page offers it under Shader source when it finds one. [What is taken from it](engineering/shader-pack.md#another-source-of-programs).
- Otherwise send a [report](reporting-issues.md).

## Where the files are

What you play and what is made on your PC is not in the folder you unpacked. It is in `%APPDATA%\app.viceh.launcher`, on the Windows drive. Paste that path into the address bar of Explorer to open it.

| In `%APPDATA%\app.viceh.launcher` | What it is | Can it be made again |
| --- | --- | --- |
| `data\7952987A\saves` | Your saves | **No** |
| `data\7952987A` | The **data folder of the game**: `settings.ini` with the F10 settings, `crashes.log`, copies of saves the launcher made (`saves-backup-...`) and what else the game stores | No |
| `data\bindings.ini` | Key bindings | No |
| `data\pc-program` | The program and the shader pack made from your copy | Yes, by Prepare |
| `cache` | Compiled pipelines and unpacked textures | Yes, while you play |
| `renderers` | Other renderers you installed with the launcher. Each has **its own saves** in `data\7952987A\saves` of its folder | The saves, no |
| `logs`, `webview`, `launcher-config.json` | The launcher's logs, its page and its settings | The settings, no |

`7952987A` is the game's number. [Requirements](requirements.md#memory-and-disk) has the sizes.

In the launcher, **Settings > Launcher > Folders** shows the folders in use and changes them. **Saves and settings** is `data`, **Shader cache** is `cache`. If you chose other folders there, or took over the saves folder of an earlier port, your files are in those.

## Remove it

1. Undo what you asked the launcher to change in Windows, such as a desktop shortcut, the entry in the Start menu or the page file. [What VIceH touches](what-it-touches.md) lists it.
2. Look in **Settings > Launcher > Folders** which folders are in use. Then close the game and the launcher.
3. Copy `data\7952987A\saves`, and the saves under `renderers` if you have that folder, to a place outside `app.viceh.launcher`, and check that the copy has files in it.
4. Delete `%APPDATA%\app.viceh.launcher` and the small `%LOCALAPPDATA%\app.viceh.launcher`. If step 2 showed folders elsewhere, delete those too, unless another port still uses them.
5. Delete the folder you unpacked.
