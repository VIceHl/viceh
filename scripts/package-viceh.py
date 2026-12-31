#!/usr/bin/env python3
"""Puts a finished VIceH build into the archive a player unpacks, and publishes nothing.

    scripts/package-viceh.py --build target/release --launcher launcher/src-tauri/target/release/larp-launcher.exe --out dist

--build      the folder with hustler.exe and hustler_game.dll
--launcher   the launcher's program, packed as viceh-launcher.exe
--out        where viceh-<version>-windows-x64.zip and its .sha256 go
--rehearse   checks everything and lists what would be packed, but writes no file
--with-libraries <folder>  only with --private: packs the libraries of Microsoft, AMD and Intel as well, from the folder scripts/get-runtimes.ps1 filled
--diagnostics  the -diag archive of a diagnostic build, with its .pdb files

What the program loads from beside itself stands in apps/game/runtime-files.txt, which `hustler prepare` reads as well.
The libraries of other makers in it stay out of the archive: the launcher fetches them from the makers' pages. LICENSE, the notes and
the credits are taken from the commit the programs were built from. Any file made from the game, anywhere in the input, ends it with an error.
"""
import argparse
import hashlib
import io
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import zipfile

REPO = Path(__file__).resolve().parents[1]
LIST = "apps/game/runtime-files.txt"
RUNTIMES = "scripts/get-runtimes.ps1"
PROGRAMS = ("hustler.exe", "hustler_game.dll", "viceh-launcher.exe")
# The list of pipelines hustler.exe is built with.
PIPELINES = "apps/game/pipelines.list.z"
# In the archive: in the source.
DOCUMENTS = {
    "LICENSE": "LICENSE",
    "README.md": "README.md",
    "CHANGELOG.md": "CHANGELOG.md",
    "CREDITS.md": "docs/credits.md",
    "licenses/Archivo-OFL.txt": "crates/larp-overlay/assets/OFL.txt",
    "licenses/libdeflate-COPYING.txt": "third-party/libdeflate-1.27/COPYING",
    "licenses/opus-COPYING.txt": "third-party/opus-1.5.2/COPYING",
}
# What the launcher takes at most (launcher/src-tauri/src/renderers.rs).
MOST_PACKED = 256 << 20
VERSION = re.compile(r"\d+\.\d+\.\d+-vh\.[1-9]\d*(-rc[1-9]\d*)?")

# Made from the game, or the game's own. By name, and by how the file begins, whatever it is called.
MADE_NAMES = {
    "vodka.exe", "larp.exe", "viceh.exe", "game_scarlett_master.exe", "render.pack", "render.pipelines", "render.pack.source.json", "empty.pack",
    "created.bin", "containers.bin", "programs-wanted.bin", ".launcher-ready.json", ".prepare-manifest",
}
MADE_ENDINGS = (".pack", ".pipelines", ".rpf", ".xvd", ".vkr", ".vkt", ".dmp", ".mdmp")
MADE_FOLDERS = {"collect-data", "pack-parts", "pack-work", "pc-program"}
MADE_TAGS = (b"HUSTLER2", b"VICPSOS1", b"VICPSHD1", b"HUPACK01", b"HPCPIPE1", b"HPCDONE", b"HPCDRAW1", b"RPF")
# `.pcdata` and `.pctext` stand only in the program made from the player's copy (crates/hustler-pc/src/system/program.rs).
MADE_SECTIONS = {b".pcdata", b".pctext"}

# What a new Windows 10 or 11 has. The C++ runtime is not among it: the programs must not need it, and AMD's, Intel's and Microsoft's libraries are
# loaded only by the game's program, which needs it itself (`hustler prepare` looks for it).
WINDOWS = {
    "advapi32", "avrt", "bcrypt", "bcryptprimitives", "cfgmgr32", "combase", "comctl32", "comdlg32", "crypt32", "cryptbase", "d3d11", "d3d12",
    "dbghelp", "dcomp", "dwmapi", "dxcore", "dxgi", "gdi32", "hid", "imm32", "iphlpapi", "kernel32", "kernelbase", "mfplat", "mfreadwrite", "ncrypt",
    "msimg32", "netapi32", "ntdll", "ole32", "oleaut32", "pdh", "powrprof", "propsys", "psapi", "rpcrt4", "secur32", "setupapi", "shcore", "shell32", "shlwapi",
    "ucrtbase", "user32", "userenv", "uxtheme", "version", "winhttp", "wininet", "winmm", "wintrust", "ws2_32", "wtsapi32", "xinput1_4",
}
CPP_RUNTIME = ("vcruntime140", "msvcp140", "concrt140")


class Refused(Exception):
    """One or more reasons why there is no archive."""

    def __init__(self, reasons):
        self.reasons = [reasons] if isinstance(reasons, str) else list(reasons)
        super().__init__("\n".join(self.reasons))


class Image:
    """What a Windows program or library says of itself: its sections and the libraries Windows loads with it."""

    def __init__(self, data):
        try:
            if data[:2] != b"MZ":
                raise ValueError
            pe = struct.unpack_from("<I", data, 0x3C)[0]
            if data[pe:pe + 4] != b"PE\0\0":
                raise ValueError
            count, optional = struct.unpack_from("<H", data, pe + 6)[0], struct.unpack_from("<H", data, pe + 20)[0]
            head = pe + 24
            if struct.unpack_from("<H", data, head)[0] != 0x20B:
                raise ValueError
            self.sections = []
            for at in range(head + optional, head + optional + 40 * count, 40):
                size, rva, raw, place = struct.unpack_from("<IIII", data, at + 8)
                self.sections.append((data[at:at + 8].rstrip(b"\0"), rva, max(size, raw), place))
            self.imports = []
            row = struct.unpack_from("<I", data, head + 112 + 8)[0]
            while row:
                name = struct.unpack_from("<I", data, self._at(row) + 12)[0]
                if not name:
                    break
                start = self._at(name)
                self.imports.append(data[start:data.index(b"\0", start)].decode("ascii"))
                row += 20
        except (ValueError, IndexError, struct.error, UnicodeDecodeError):
            raise Refused("is no 64-bit Windows program") from None

    def _at(self, rva):
        for _, start, size, place in self.sections:
            if start <= rva < start + size:
                return rva - start + place
        raise ValueError


def runtime_files(text):
    """The list the preparation reads: (path, whether it comes from another maker). Those lie in folders, what is ours beside hustler.exe."""
    found = []
    for line in text.splitlines():
        if line.strip() and not line.startswith("#"):
            word, _, path = line.partition(" ")
            parts = path.split("/")
            if word not in ("needed", "optional", "licence") or not path or any(part in ("", ".", "..") for part in parts) or "\\" in path or ":" in path:
                raise Refused(f"{LIST}: not understood: {line}")
            found.append((path, len(parts) > 1))
    return found


def pinned(script):
    """The SHA-256 get-runtimes.ps1 names for each `folder/file`."""
    sums, folder = {}, None
    for line in script.splitlines():
        if found := re.search(r"^\s*Folder = '([^']+)'", line):
            folder = found[1]
        elif found := re.search(r"New-RuntimeFile '([^']+)' '([0-9A-Fa-f]{64})'", line):
            sums[f"{folder}/{found[1]}".lower()] = found[2].lower()
    return sums


def build_id(data):
    """As the launcher's updater reads it. `None` without one, or when a file names two."""
    found = set(re.findall(rb"VODKA-BUILD-ID:([0-9a-fA-F]{12}-[0-9]{14});", data))
    return found.pop().decode() if len(found) == 1 else None


def made_from_the_game(name, data):
    """Why a file must never leave this computer, or `None`."""
    parts = name.lower().split("/")
    if parts[-1] in MADE_NAMES or parts[-1].endswith(MADE_ENDINGS) or MADE_FOLDERS & set(parts):
        return "a file of the game or made from it, by its name"
    if data.startswith(MADE_TAGS):
        return "made from the game, by its content"
    if data.startswith(b"MZ"):
        try:
            sections = {name for name, *_ in Image(data).sections}
        except Refused:
            return None
        if sections & MADE_SECTIONS:
            return "a program made from the game's own"
    return None


def look_through(folder):
    """The names of everything in an input folder that was made from the game. (Cargo's own folders below it hold no result.)"""
    skipped = {"build", "deps", "examples", "incremental", ".fingerprint"}
    found = []
    for at, folders, files in os.walk(folder):
        if Path(at) == folder:
            folders[:] = [name for name in folders if name not in skipped]
        for name in sorted(files):
            path = Path(at) / name
            relative = path.relative_to(folder).as_posix()
            with path.open("rb") as file:
                begin = file.read(8)
                data = begin + file.read() if begin.startswith(b"MZ") else begin
            if why := made_from_the_game(relative, data):
                found.append(f"{path}: {why}")
    return found


def private_paths(data):
    """Folders of the person who built it, which compilers write into programs, and code that asks where it was built."""
    # Wherever the source or the build stood, whatever that folder is called.
    built = rb"[A-Za-z]:[\\/](?:[\x20-\x7e]{0,200}?[\\/])?(?:crates[\\/]|src-tauri|release[\\/]build[\\/])"
    # In UTF-16 every other byte of such a path is nought.
    data = b"\0".join((data, data[::2], data[1::2]))
    return sorted({found.decode("ascii", "replace") for found in re.findall(built + rb"|[A-Za-z]:[\\/]+Users[\\/]+[^\\/\0\"'<>|]{1,64}|/home/[^/\0\s\"']{1,64}", data, re.I)})


def from_git(commit):
    def read(path):
        done = subprocess.run(["git", "-C", str(REPO), "show", f"{commit}:{path}"], capture_output=True, check=False)
        if done.returncode:
            raise Refused(f"{path} is not in commit {commit}")
        return done.stdout
    return read


def gather(build, launcher, source, commit, *, libraries=None, diagnostics=False, private=False):
    """Everything that goes into the archive as {name: bytes}, or [`Refused`] with all that is wrong. `libraries`: the folder of the other makers' files, for a private archive."""
    if libraries and not private:
        raise Refused("the libraries of other makers go into a --private archive only")
    wrong = []
    for folder in dict.fromkeys(filter(None, (build, libraries))):
        if not folder.is_dir():
            raise Refused(f"{folder} is no folder")
        wrong += look_through(folder)
    files = {}

    def take(name, path):
        try:
            files[name] = path.read_bytes()
        except OSError:
            wrong.append(f"{name} is missing: {path}")

    for name in PROGRAMS:
        take(name, launcher if name == "viceh-launcher.exe" else build / name)
    listed = runtime_files(source(LIST).decode())
    sums = pinned(source(RUNTIMES).decode())
    for path, theirs in listed:
        if not theirs and path not in files:
            wrong.append(f"{path} stands in {LIST} and not in the archive")
        if not theirs or not libraries:
            continue
        take(path, libraries / path)
        if path in files:
            expected = sums.get(path.lower())
            if expected is None:
                wrong.append(f"{path}: {RUNTIMES} names no SHA-256 for it")
            elif hashlib.sha256(files[path]).hexdigest() != expected:
                wrong.append(f"{path} is not the version {RUNTIMES} names")
    try:
        pipelines = source(PIPELINES)
    except Refused:
        pipelines = None
    if pipelines is not None and not pipelines.startswith(b"VICPSLZ1"):
        wrong.append(f"{PIPELINES} is no packed list of pipelines")
    elif pipelines is not None and "hustler.exe" in files and pipelines not in files["hustler.exe"]:
        wrong.append(f"hustler.exe was not built with {PIPELINES} of the source")
    for name, path in DOCUMENTS.items():
        try:
            files[name] = source(path)
        except Refused as error:
            wrong += error.reasons
    if diagnostics:
        for path in sorted(build.glob("hustler*.pdb")):
            files[path.name] = path.read_bytes()

    builds = {}
    for name, data in files.items():
        if not data:
            wrong.append(f"{name} is empty")
        if why := made_from_the_game(name, data):
            wrong.append(f"{name}: {why}")
        if not name.endswith((".exe", ".dll")):
            continue
        try:
            image = Image(data)
        except Refused as error:
            wrong.append(f"{name} {error}")
            continue
        for library in image.imports:
            known = library.lower().removesuffix(".dll")
            folder = name.rpartition("/")[0]
            beside = {n.lower() for n in files if n.rpartition("/")[0] == folder}
            if known in WINDOWS or known.startswith(("api-ms-win-", "ext-ms-win-")) or library.lower() in beside:
                continue
            if name in PROGRAMS or not known.startswith(CPP_RUNTIME):
                wrong.append(f"{name} needs {library}, which neither Windows nor the archive has")
        if name in PROGRAMS:
            builds[name] = build_id(data)
            paths = private_paths(data)
            if paths and not private:
                wrong.append(f"{name} names folders of the person who built it: {', '.join(paths)} (build with --remap-path-prefix, or --private for an archive that stays here)")
    if len(builds) == len(PROGRAMS):
        for name, stamp in builds.items():
            if stamp is None:
                wrong.append(f"{name} says no build: set VODKA_BUILD_ID to <12 hex of the commit>-<yyyyMMddHHmmss>, the same for both builds")
        stamps = {stamp for stamp in builds.values() if stamp}
        if len(stamps) > 1:
            wrong.append("the programs are of different builds: " + ", ".join(f"{name} {stamp}" for name, stamp in builds.items()))
        for stamp in stamps:
            if not commit.startswith(stamp[:12].lower()):
                wrong.append(f"built from {stamp[:12]}, while the source is at {commit[:12]} (--commit names another)")
    if wrong:
        raise Refused(dict.fromkeys(wrong))
    return files


def zipped(files):
    """The same files give the same archive, whenever and wherever."""
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name in sorted(files):
            member = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            member.compress_type = zipfile.ZIP_DEFLATED
            member.create_system = 0
            archive.writestr(member, files[name])
    data = out.getvalue()
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        if {name: archive.read(name) for name in archive.namelist()} != files:
            raise Refused("the archive does not read back as it was packed")
    if len(data) > MOST_PACKED:
        raise Refused(f"the archive has {len(data):,} bytes, the launcher takes {MOST_PACKED:,} at most")
    return data


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", type=Path, required=True)
    parser.add_argument("--launcher", type=Path, required=True)
    parser.add_argument("--with-libraries", type=Path, metavar="FOLDER")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--version", help="without it the one in crates/larp-core/src/release.rs")
    parser.add_argument("--commit", default="HEAD", help="the commit the programs were built from (default: HEAD)")
    parser.add_argument("--diagnostics", action="store_true")
    parser.add_argument("--private", action="store_true", help="for a test that stays here: folder names of the builder in the programs are no error")
    parser.add_argument("--rehearse", action="store_true")
    options = parser.parse_args(arguments)
    if not options.out and not options.rehearse:
        parser.error("--out or --rehearse")
    try:
        found = subprocess.run(["git", "-C", str(REPO), "rev-parse", "--verify", f"{options.commit}^{{commit}}"], capture_output=True, text=True, check=False)
        if found.returncode:
            raise Refused(f"{options.commit} is no commit here")
        commit = found.stdout.strip()
        source = from_git(commit)
        version = options.version
        if not version:
            version = re.search(r'pub const VERSION: &str = "([^"]+)"', source("crates/larp-core/src/release.rs").decode())[1]
        if not VERSION.fullmatch(version):
            raise Refused(f"{version} is no version the launcher reads (0.9.2-vh.1, 0.9.2-vh.1-rc1)")
        name = f"viceh-{version}-windows-x64{'-diag' if options.diagnostics else ''}.zip"
        files = gather(options.build, options.launcher, source, commit, libraries=options.with_libraries,
                       diagnostics=options.diagnostics, private=options.private)
        data = zipped(files)
        line = f"{hashlib.sha256(data).hexdigest()}  {name}"
        results = {name: data, f"{name}.sha256": f"{line}\n".encode()}
        try:
            source(PIPELINES)
            listed = True
        except Refused:
            listed = False
        if not options.rehearse and (there := [str(options.out / file) for file in results if (options.out / file).exists()]):
            raise Refused([f"{path} is there already" for path in there])
    except Refused as error:
        for reason in error.reasons:
            print(f"error: {reason}", file=sys.stderr)
        print("No archive was made.", file=sys.stderr)
        return 1
    for file in sorted(files):
        print(f"{len(files[file]):>14,}  {file}")
    print(f"{sum(map(len, files.values())):>14,}  in {len(files)} files, {len(data):,} packed")
    if not listed:
        print(f"Without {PIPELINES}: the first preparation starts the game once to record its pipelines.")
    if not options.with_libraries:
        print("Without the libraries of Microsoft, AMD and Intel: the launcher fetches them.")
    print("For the description of the release, which the launcher compares as well:")
    print(line)
    if options.rehearse:
        print("Rehearsal: nothing was written.")
        return 0
    options.out.mkdir(parents=True, exist_ok=True)
    for file, content in results.items():
        path = options.out / file
        part = path.with_name(path.name + ".part")
        part.write_bytes(content)
        part.replace(path)
        print(path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
