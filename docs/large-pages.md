# Large pages and the `viceh-lpages` helper

Optional, and off unless you turn it on. VIceH runs in full without it.

> [!CAUTION]
> The helper starts with the rights of Windows' own SYSTEM account. If you cannot audit [its source](../apps/pages/src/main.rs), or do not trust it, do not install it. The gain measured so far is small, and an ordinary player loses little without it.

> [!WARNING]
> **Do not use large pages in multiplayer.** Multiplayer is already a risk of its own, because servers can load scripts into your game. Large pages add another one: the combination is untested, and it is not considered stable or recommended.

<!-- contents -->
**Contents**

- [What it does](#what-it-does)
- [Why a separate program](#why-a-separate-program)
- [How it is closed off](#how-it-is-closed-off)
- [Mods](#mods)
- [What risk is left](#what-risk-is-left)
- [When to leave it off](#when-to-leave-it-off)
- [Turning it on, and taking it out](#turning-it-on-and-taking-it-out)
- [What it gains](#what-it-gains)
- [Audits are welcome](#audits-are-welcome)
- [Source](#source)
<!-- /contents -->

## What it does

Windows deals out memory in pages of 4 KiB. The processor has to look up where each page lies, and it remembers only some of them. One page of 2 MiB stands for 512 small ones, so it has fewer places to look up. VIceH puts the program and up to 1,768 MiB of the engine's largest heaps into such pages. It is memory the game uses anyway.

## Why a separate program

Windows gives large pages only to a program with the right "Lock pages in memory". The game does not get that right. Mods run inside the game, and whatever the game may do, they may do too. So a small helper has the right, hands over the memory and ends.

## How it is closed off

| Measure | Effect |
| --- | --- |
| The game never runs as administrator with it | VIceH refuses large pages if the game was started that way |
| The helper drops every Windows privilege but the one it needs | Before it listens, and for good as long as it runs. The account it runs under stays the same, see [below](#what-risk-is-left) |
| It accepts one number, the amount, and whether the memory is for the program itself | No path, file name or command, so there is nothing to make it open or start |
| It serves one program, once | It waits 3 minutes at the most, answers and ends. It is no permanent service |
| Only from this PC | Connections over the network are refused |
| At most 4 GiB, and 6 GiB have to stay free | It gives nothing if the PC would run short |
| The game gets a handle to that memory only | It can map it, and cannot reach the helper or another program through it |
| The game checks who is on the other end | The other side has to belong to Windows or to an administrator |
| It lies where only administrators may write | Another program without their rights cannot replace it |

For the last one, the script puts the helper under `Program Files` and `-Action status` checks who may change it.

## Mods

A mod in the game gets no new right from this. It could already read and change the game's memory, and use your files with the rights of your account. That is true for every mod, with large pages or without. Large pages do not shield you from a harmful mod either.

Some mods change the game's code after the start. Windows does not allow that in large pages, so VIceH makes the one page concerned writable again and leaves it so. Some single-player mods were started with it for a minute each. Their menus and long play were not tested.

## What risk is left

- **The helper starts as Windows' own SYSTEM account.** A fault in it would weigh more than one in an ordinary program. That is why it is short, takes so little and ends at once. Its [source](../apps/pages/src/main.rs) is one short file. Nobody outside the project has reviewed it.
- **Any program of somebody signed in at this PC can ask before the game does.** It would get the memory and nothing else, and the game would start with ordinary pages. Memory it holds stays taken until it ends.
- **The game's code is protected a little less.** The shared memory can be mapped as writable and as executable, so code already running inside the game has an easier way to change it. It gains no rights outside the game by that.
- **Windows cannot move this memory to the disk.** With little RAM, other programs get slow sooner.

## When to leave it off

- with any mod that loads scripts from a server;
- with mods you do not trust, though those are better not used at all;
- with 16 GB of RAM or less, unless you have checked that enough stays free;
- when you look for the cause of a crash. Try without it first;
- when you do not trust it, or cannot audit the source.

## Turning it on, and taking it out

The release does not carry the helper, on purpose. Whoever wants it builds it from source they have read. Without it, the switch in the launcher does nothing and the game starts with ordinary pages. The steps below were run on Windows 11, from installing to removing.

**Build it**, in the root of the [source](building.md):

```powershell
cargo build --release --locked -p viceh-lpages
```

The program is then `target\release\viceh-lpages.exe`, or in the folder that `CARGO_TARGET_DIR` names.

**Install and use it.** The [script](../scripts/viceh-lpages.ps1) needs a PowerShell started as administrator, in the same folder:

```powershell
.\scripts\viceh-lpages.ps1 -Action install -Exe .\target\release\viceh-lpages.exe
.\scripts\viceh-lpages.ps1 -Action start
```

`install` is needed once. `start` is needed before each start of the game: the helper then waits 3 minutes for one game. In the launcher, turn on **Settings > Advanced > Large memory pages (experimental)**.

If Windows blocks scripts, put `powershell -ExecutionPolicy Bypass -File` before the line.

**Check it:**

```powershell
.\scripts\viceh-lpages.ps1 -Action status -Exe .\target\release\viceh-lpages.exe
```

This shows where the helper lies, its SHA-256, whether it is the one you built, whether only administrators can change it, and whether its task is allowed or blocked. The game's log says `viceh-lpages: N MiB in pages of 2048 KiB were handed over`, or `ordinary pages only` and why.

While you play, F9 can show it too: turn on **Large pages** under [the F9 figures](settings.md#display-and-overlay). It says how much of the memory is in use, or "none" if it did not come.

**Block it without removing it.** `-Action block` disables its Windows task, and `-Action unblock` allows it again. In the Task Scheduler this is **Disable** on the task `viceh-lpages`. The switch in the launcher cannot get round it.

**Remove it.** `-Action remove` deletes the task and the file, and the folder `VIceH` under `Program Files` if it is empty. Then turn off the switch in the launcher. Nothing else is left.

The task has no trigger, so nothing starts it by itself, and only administrators can start it.

## What it gains

Little, in the measurements made so far. There is no published comparison. A processor with a large cache can gain less or nothing.

## Audits are welcome

This is an open invitation to audit the whole repository, and above all [`apps/pages`](../apps/pages). Useful results are:

- a confirmation that the code is not malicious, with the commit you read;
- a weakness, or a way to give the helper fewer rights;
- a change that makes it more stable.

Open an [issue](https://git.gtahub.st/VIceH/viceh/issues) for any of them, there is a form for audits. If a weakness could be used against players, leave the details out of the issue and ask there for a private way to send them.

## Source

- [The helper](../apps/pages/src/main.rs), one short file, and [the script](../scripts/viceh-lpages.ps1) that installs and removes it
- [The game's side](../crates/hustler-pc/src/system/viceh_pages.rs) and [how the program moves into large pages](../crates/hustler-pc/src/system/viceh_image.rs)
- [Everything VIceH touches on your PC](what-it-touches.md)
