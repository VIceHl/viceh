# Building

<!-- contents -->
**Contents**

- [Toolchain](#toolchain)
- [Commands](#commands)
- [Files beside the program](#files-beside-the-program)
- [Package the PC renderer](#package-the-pc-renderer)
- [Build with a compiler profile](#build-with-a-compiler-profile)
- [Build and launch checklist](#build-and-launch-checklist)
<!-- /contents -->

## Toolchain

The repository pins Rust 1.98.1 and the `x86_64-pc-windows-msvc` target in `rust-toolchain.toml`. Install the Visual C++ build tools and Windows SDK for that Rust target. The renderer also compiles its HLSL source with DirectX Shader Compiler. It looks for `dxc.exe` in the installed Windows SDK. Set `DXC` to another compiler path if needed. Keep the matching `dxil.dll` beside that compiler. This build does not need Clang.

## Commands

Build the PC program tool and its library:

```powershell
cargo build --release -p hustler-game
```

Build the launcher. It needs Node.js 24 and pnpm:

```powershell
cd launcher
pnpm install --frozen-lockfile
pnpm run build
cd src-tauri
cargo build --release
```

Make a program from a matching local executable:

```powershell
cargo run --release -p hustler-game -- pc-program <input.exe> <output.exe> [version-label]
```

The tool checks the input file's BLAKE3 hash against the version pinned in the source. It stores the optional label in the generated program. If you omit the label, it stays empty.

Build the shader pack from the installed game:

```powershell
cargo run --release -p hustler-game -- prepare --game <game folder> --out <output folder>
```

`hustler.exe` brings the [pipeline list](engineering/pipeline-list.md) of its source, so the game does not have to be opened to record one. [Shader pack](engineering/shader-pack.md) describes each step.

## Files beside the program

The generated program needs these files in its folder:

- `hustler_game.dll`, from the build
- `render.pack` and `render.pipelines`, which `prepare` writes
- the runtime libraries named in `apps/game/runtime-files.txt`: Microsoft's Direct3D 12 runtime in `D3D12`, FSR in `fsr` and XeSS in `xess`

`prepare` copies them from the folder of `hustler.exe` and compares each copy. It stops when `hustler_game.dll` or the Direct3D 12 runtime is missing. Without FSR or XeSS the game runs, and that upscaler is not offered.

The launcher fetches the runtime libraries from their makers, under [**System > Libraries**](launcher.md#libraries). For a build folder without the launcher, this script does the same:

```powershell
.\scripts\get-runtimes.ps1 -Destination target\release -Components D3D12,FSR,XeSS
```

Preparation also needs the Microsoft Visual C++ runtime (x64) in Windows, because the game and the AMD and Intel libraries use it. It stops with a link to the installer when Windows has none. `hustler.exe` and `hustler_game.dll` have that runtime linked in and start without it.

The packer in `tools/render-pack` is older and not needed. `scripts/build-release.ps1` packages the earlier renderer, not this one.

## Package the PC renderer

Set `VODKA_BUILD_ID` to `<first 12 hex digits of the commit>-<yyyyMMddHHmmss>` for both the `hustler-game` and the launcher build. The launcher uses it to tell which files belong together. Then list what the archive would hold, without writing anything:

```powershell
python scripts/package-viceh.py --build target/release --launcher launcher/src-tauri/target/release/larp-launcher.exe --rehearse
```

Replace `--rehearse` with `--out dist` to write `viceh-<version>-windows-x64.zip` and its `.sha256`.

The script stops in these cases:

- a required file is missing
- the programs come from different builds
- a program needs a library that neither Windows nor the archive has
- the input folder holds a program or a pack made from the game
- a program contains a folder name of the PC it was built on, which `--remap-path-prefix` in `RUSTFLAGS` prevents

The archive holds no library of Microsoft, AMD or Intel. For a test that stays on your own PCs, `--private --with-libraries <folder>` packs them too, from a folder `get-runtimes.ps1` filled, and checks their SHA-256.

It uploads nothing.

## Build with a compiler profile

A normal build works without a profile. The release has one, and [Performance](performance.md#the-compiler-profile-pgo) says what it is for. A profile belongs to the source and the compiler version it was made with. Make a new one after larger changes, because an old one can make the program slower.

`llvm-profdata` comes with `rustup component add llvm-tools`. It lies below `rustc --print sysroot`, in `lib/rustlib/x86_64-pc-windows-msvc/bin`.

1. Make the build that counts. `pc_train` lets it write its counts when the game ends:

   ```powershell
   $env:RUSTFLAGS = '--cfg pc_train -C target-cpu=x86-64-v3 -C profile-generate=C:/profile'
   cargo build --release -p hustler-game --target-dir target/train
   ```

2. Prepare the game with this build, play or fly the route you want it to learn, and leave the game in the normal way. It is slower than a normal build.
3. Merge the counts and build again:

   ```powershell
   llvm-profdata merge -o C:/profile/merged.profdata (Get-ChildItem C:/profile/*.profraw)
   $env:RUSTFLAGS = '-C target-cpu=x86-64-v3 -C profile-use=C:/profile/merged.profdata'
   cargo build --release -p hustler-game
   ```

The release is built the same way, with a few more flags: `--locked`, and `--remap-path-prefix` to keep local paths out of the program. The commands above have not been run from start to end as written here.

The compiler does not say so when a profile does not belong to the program. A profile that does not match brings nothing, so make it from the code you build.

`-C target-cpu=x86-64-v3` needs a processor with AVX2. Keep the profile to yourself or delete it. It is not part of the source.

## Build and launch checklist

| Step | Input | Output or verification |
| --- | --- | --- |
| Check the toolchain | Repository toolchain file, MSVC, Windows SDK and matching DXC files | Verify the configured compiler is available. |
| Build the program tool | `cargo build --release -p hustler-game` | The program tool and `hustler_game.dll` in the release target output. |
| Create the local executable | The exact owned game executable accepted by the source check | A separate output file. Keep the input executable and saves untouched. |
| Prepare local renderer data | The installed game and `hustler prepare` | `render.pack` and `render.pipelines`. Check the program count and the failures it reports. |
| Assemble | Generated executable, matching DLL, pack, pipeline list and runtime libraries | `prepare` puts them together. Configure the game, data and cache folders as described by the source for that build. |
| Verify | The assembled local program | Check startup and the first image before testing settings. |

What preparation makes is tied to the game, the build and the graphics card. Never publish it.
