# Changelog

The earlier releases are in the archived project that VIceH started from. This file starts at the first release candidate.

## 0.9.2-vh.1-rc1 - Release candidate

First release candidate of VIceH: version `0.9.2-vh.1-rc1`, for the launcher too.

**Known limits in this candidate**

- Cars can flicker or jump slightly at times. No setting has been shown to fix it.
- After the upscaling mode was changed in F10 while playing, dark squares and wrong lighting were seen once. A restart of the game helped. Choose the mode in the launcher before you start.
- Large pages are optional and off by default. The helper they need is not in the release: it has to be [built and installed by hand](docs/large-pages.md). They were not tested for long play or mod menus. Do not use them in multiplayer.
- Tested on AMD RDNA 4 (RX 9060 XT 16 GB) with Windows 11. NVIDIA, Intel and other AMD cards are untested, and Linux was not tested.
- With XeSS frame generation, frames are shown at uneven intervals. The cause is not known yet. FSR frame generation did not show this in the same test.
- The first benchmark flights, with frame generation off and with FSR 2x, each in tables of their own, are in [viceh-metrics](https://git.gtahub.st/VIceH/viceh-metrics), with the conditions and the raw frame times.
- The first preparation takes long: about 17 minutes with a six-core Ryzen 5 5500X3D.

**Changes in this candidate**

- `hustler prepare` makes the shader pack on your PC. `hustler.exe` brings a [list of program hashes and Direct3D settings](docs/engineering/pipeline-list.md), so the game does not have to be opened first to record one. Without it, the game opens once without a picture, and a small window says so and counts what was found. See [shader pack](docs/engineering/shader-pack.md).
- Ray tracing programs can also come from an installed [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) build. This is off unless you choose it.
- One loading window shows the steps before play and how much is done, in 15 languages.
- Distant ray traced shadows no longer show stripes with a pack made from the game files. The second translator read the lists of screen tiles with too few bits for the column.
- The project is now called VIceH. The documentation uses the new name, and the README credits the port base. Program files keep their names for now.
- The launcher has a settings folder of its own, `app.viceh.launcher`. It does not take over the settings of the launcher VIceH was made from. That one's saves are offered for import, and you choose.
- The launcher writes nothing into the game's folder. Key bindings are saved in its data folder. A `bindings.ini` that is already in the game's folder is read and copied, not changed.
- The download no longer holds the libraries of Microsoft, AMD and Intel. The launcher fetches them from the makers' official pages when you click **Get libraries**, checks each one, and shows its SHA-256 and where it comes from. A file that another port on the PC already has is copied instead. A DLL of your own can be used in place of each. A broken download goes on where it stopped, or starts again if the server cannot do that. [Libraries](docs/launcher.md#libraries).
- An update brings the launcher and the game build together, or the launcher only. The build you had stays, and one click goes back to it. Nothing is downloaded before you click.
- The notice about a new version can wait until the next start, or skip that version. The settings choose whether you are told about all versions, finished versions only, or none. Finished versions are offered to everybody, newer candidates only to a candidate unless you choose otherwise.
- The launcher can add itself to the Start menu, so that Windows search finds it although nothing was installed. It is off until you click **Add to Start menu**, in the guided setup or under **Settings**, **Launcher**. If you move the folder, the shortcut is corrected at the next start of the launcher.
- Advice about the PC can be hidden and shown again. Errors cannot.
- The launcher no longer downloads VIrage or the Reflex 2 Frame Warp library. For the benchmark, get [VIrage](https://github.com/VIrage-bench/VIrage/releases) from its own page and choose its folder.
- The first start with the PC renderer uses what the launcher shows for Auto: a resolution that fits the display, up to 2560×1440, and a 60 FPS limit. FSR and XeSS stay off until you choose them or a quality preset, which turns on FSR and its frame generation.
- Reads the game adds while an earlier batch is still running could be lost. Now they go out with the next batch. Adapted from [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued).
- A burst of urgent reads no longer puts the next urgent ones behind background reads. Adapted from [Hustler-ReCity](https://git.gtahub.st/pixl27/CoinTosser).
- Data that does not unpack is read again from the drive itself before the game gives up, and the log says what was damaged. Adapted from [Darner](https://git.gtahub.st/TrustNo1/Darner) by way of Hustler-ReCity.
- Three waits on the graphics card that were missing are there now: before a texture still being read is copied over, before the lit windows of distant buildings are drawn, and before the picture's brightness is measured. Adapted from [Tequila](https://github.com/recompdev/tequila) and Darner by way of Hustler-ReCity. The wait for the windows was found by BUZZARDGTA and fixed by Obuk0 in VODKA.
- The game's window has a name and icon of its own in the taskbar.
- Shader preparation shows one progress bar for translating and compiling, with a count in both steps. Its temporary parts are deleted when it is done.
- The full F9 overlay has a switch for each figure, in F10 and in the launcher under Display. New are the card's clock, temperature and power, the processor's clock and power, the busiest thread and the reserved memory. RAM now shows what is in use. See [settings](docs/settings.md#display-and-overlay).
- The launcher, F9, F10 and the notices have a new look, in two designs: VIceH, the default, and VIceH-Marina, with a menu at the side, round corners and glass. The look of before is there as Classic. Glass, corners, accents, opacity and the place of F9 can each be changed, in the launcher or in F10 while the game runs. See [the look](docs/settings.md#the-look).
- The simple F9 can be one line along the edge of the screen. On a monitor wider than the picture F9 stands on the black bar. It also says what limits the frame rate, how many frames stuttered, and at which size the game draws.
- F10 has two new tabs: Quick, with what is changed most, and Panels.
- A theme chosen in the launcher changes the panels of the running game. New is a light theme, Sunrise.
- The panels in the game (F9, F10 and the notices) are purple and pink unless a theme is chosen. The orange theme of the port base is now called `ember-vodka`, and its old name `ember` still works.
- On Windows, the borderless window now covers the whole monitor when its aspect differs from the picture's. The picture is centred with black bars, and the mouse in the game's menus and map follows it. DLSS Frame Generation still uses a window fitted to the picture. Set `LARP_BORDERLESS_FIT=window` to always use that window. Wine and `LARP_BORDERLESS_STRETCH` work as before.
