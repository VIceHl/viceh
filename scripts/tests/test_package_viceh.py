import contextlib
import hashlib
import importlib.util
import io
from pathlib import Path
import shutil
import struct
import tempfile
import unittest
from unittest import mock
import zipfile

SCRIPT = Path(__file__).resolve().parents[1] / "package-viceh.py"
SPEC = importlib.util.spec_from_file_location("package_viceh", SCRIPT)
PACKAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACKAGE)

COMMIT = "0123456789ab" + "c" * 28
STAMP = "0123456789ab-20261229120000"


def image(imports=("KERNEL32.dll",), sections=(b".text",), extra=b""):
    """A 64-bit image with one page of data, which holds the table of imports."""
    body = bytearray(20 * (len(imports) + 1))
    for i, name in enumerate(imports):
        struct.pack_into("<I", body, 20 * i + 12, 0x1000 + len(body))
        body += name.encode() + b"\0"
    body += extra
    head = bytearray(0x400)
    head[:2] = b"MZ"
    struct.pack_into("<I", head, 0x3C, 0x80)
    head[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HH", head, 0x84, 0x8664, len(sections))
    struct.pack_into("<H", head, 0x80 + 20, 240)
    struct.pack_into("<H", head, 0x98, 0x20B)
    struct.pack_into("<I", head, 0x98 + 112 + 8, 0x1000)
    for i, name in enumerate(sections):
        at = 0x98 + 240 + 40 * i
        head[at:at + len(name)] = name
        struct.pack_into("<IIII", head, at + 8, len(body), 0x1000 * (i + 1), len(body), 0x400)
    return bytes(head + body)


def program(stamp=STAMP, **more):
    return image(extra=f"VODKA-BUILD-ID:{stamp};".encode(), **more)


class Package(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.at = Path(temp.name)
        self.build, self.runtimes, self.out = self.at / "build", self.at / "runtimes", self.at / "out"
        self.launcher = self.at / "larp-launcher.exe"
        listing = (PACKAGE.REPO / PACKAGE.LIST).read_text()
        self.listed = [path for path, _ in PACKAGE.runtime_files(listing) if path != "hustler_game.dll"]
        self.put(self.build / "hustler.exe", program())
        self.put(self.build / "hustler_game.dll", program())
        self.put(self.build / "hustler_game.pdb", b"symbols")
        self.put(self.launcher, program())
        pins = []
        for path in self.listed:
            data = image(extra=path.encode()) if path.endswith(".dll") else path.encode()
            self.put(self.runtimes / path, data)
            folder, _, name = path.partition("/")
            pins.append(f"  Folder = '{folder}'\n  (New-RuntimeFile '{name}' '{hashlib.sha256(data).hexdigest().upper()}')")
        self.source = {path: f"content of {path}".encode() for path in PACKAGE.DOCUMENTS.values()}
        self.source[PACKAGE.LIST] = listing.encode()
        self.source[PACKAGE.RUNTIMES] = "\n".join(pins).encode()
        self.source["crates/larp-core/src/release.rs"] = b'pub const VERSION: &str = "0.9.2-vh.1-rc1";'

    def put(self, path, data):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def read(self, path):
        if path not in self.source:
            raise PACKAGE.Refused(f"{path} is not in commit")
        return self.source[path]

    def run_it(self, *more, libraries=False):
        said, wrong = io.StringIO(), io.StringIO()
        found = mock.Mock(returncode=0, stdout=COMMIT + "\n")
        with mock.patch.object(PACKAGE, "from_git", lambda _: self.read), mock.patch.object(PACKAGE.subprocess, "run", return_value=found), \
                contextlib.redirect_stdout(said), contextlib.redirect_stderr(wrong):
            code = PACKAGE.main(["--build", str(self.build), "--launcher", str(self.launcher), "--out", str(self.out), *more,
                                 *(["--private", "--with-libraries", str(self.runtimes)] if libraries else [])])
        return code, said.getvalue(), wrong.getvalue()

    def refused(self, *words, libraries=False):
        code, _, wrong = self.run_it(libraries=libraries)
        self.assertEqual(1, code)
        for word in words:
            self.assertIn(word, wrong)
        self.assertFalse(self.out.exists())

    def test_the_archive_holds_the_list_and_nothing_else(self):
        self.put(self.build / "hustler.pdb", b"symbols")
        self.put(self.build / "something.txt", b"left over")
        code, said, wrong = self.run_it()
        self.assertEqual((0, ""), (code, wrong))
        name = "viceh-0.9.2-vh.1-rc1-windows-x64.zip"
        self.assertEqual({name, name + ".sha256"}, {path.name for path in self.out.iterdir()})
        data = (self.out / name).read_bytes()
        self.assertEqual(f"{hashlib.sha256(data).hexdigest()}  {name}\n", (self.out / (name + ".sha256")).read_text())
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            names = set(archive.namelist())
            self.assertEqual(self.launcher.read_bytes(), archive.read("viceh-launcher.exe"))
        self.assertEqual({*PACKAGE.PROGRAMS, *PACKAGE.DOCUMENTS}, names)
        self.assertIn("the launcher fetches them", said)
        for file in names:
            self.assertIn(file, said)
        self.assertIn(f"{len(self.launcher.read_bytes()):,}  viceh-launcher.exe", said)
        # A second one does not replace the first.
        code, _, wrong = self.run_it()
        self.assertEqual(1, code)
        self.assertIn("is there already", wrong)
        self.assertEqual(data, (self.out / name).read_bytes())
        (self.out / name).unlink()
        (self.out / (name + ".sha256")).unlink()
        self.run_it()
        self.assertEqual(data, (self.out / name).read_bytes(), "the same input gives the same archive")

    def test_a_rehearsal_says_all_and_writes_nothing(self):
        before = sorted(self.at.rglob("*"))
        code, said, _ = self.run_it("--rehearse")
        self.assertEqual(0, code)
        self.assertNotIn("D3D12/D3D12Core.dll", said)
        self.assertIn("nothing was written", said)
        self.assertEqual(before, sorted(self.at.rglob("*")))

    def test_the_libraries_of_other_makers_go_only_into_a_private_archive(self):
        code, _, wrong = self.run_it("--with-libraries", str(self.runtimes))
        self.assertEqual(1, code)
        self.assertIn("--private archive only", wrong)
        code, said, _ = self.run_it("--rehearse", libraries=True)
        self.assertEqual(0, code)
        for file in self.listed:
            self.assertIn(file, said)
        self.assertTrue({"D3D12/D3D12Core.dll", "xess/libxess.dll", "fsr/amd_fidelityfx_loader_dx12.dll"} <= set(self.listed))
        (self.runtimes / "xess/libxell.dll").unlink()
        self.assertEqual(1, self.run_it("--rehearse", libraries=True)[0])

    def test_a_library_of_ours_in_the_list_is_in_the_archive(self):
        self.source[PACKAGE.LIST] += b"\nneeded another.dll\n"
        self.refused("another.dll stands in")

    def test_a_file_made_from_the_game_ends_it(self):
        made = {
            "vodka.exe": program(), "viceh.exe": program(), "render.pack": b"x", "render.pipelines": b"x", "game_scarlett_master.exe": b"x",
            "shaders.rpf": b"x", "sub/created.bin": b"x", "pc-program/anything.txt": b"x", "Render.Pack": b"x",
            # Under a harmless name.
            "notes.txt": b"HUSTLER2 pack", "list.txt": b"VICPSOS1....", "shaders.dat": b"VICPSHD1", "done.dat": b"HPCDONE4",
            "tool.exe": image(sections=(b".text", b".pcdata", b".pctext")),
        }
        for folder in (self.build, self.runtimes):
            for name, data in made.items():
                with self.subTest(folder=folder.name, name=name):
                    self.put(folder / name, data)
                    self.refused(str(folder / name), "No archive was made", libraries=folder == self.runtimes)
                    (folder / name).unlink()
        self.put(self.build / "hustler.exe", program(sections=(b".text", b".pcdata")))
        self.refused("hustler.exe: a program made from the game's own")
        self.put(self.build / "hustler.exe", program())
        self.put(self.build / "pipelines.list", b"VICPSOS1" + b"x" * 100)
        self.refused("pipelines.list: made from the game")

    def test_each_file_that_is_missing_ends_it(self):
        for name, path in [("hustler.exe", self.build / "hustler.exe"), ("hustler_game.dll", self.build / "hustler_game.dll"),
                           ("viceh-launcher.exe", self.launcher), *((path, self.runtimes / path) for path in self.listed)]:
            with self.subTest(name=name):
                data = path.read_bytes()
                path.unlink()
                theirs = path.is_relative_to(self.runtimes)
                self.refused(f"{name} is missing", libraries=theirs)
                self.put(path, b"")
                self.refused(name, libraries=theirs)
                self.put(path, data)
        for path in PACKAGE.DOCUMENTS.values():
            with self.subTest(name=path):
                data = self.source.pop(path)
                self.refused(path)
                self.source[path] = data
        self.assertEqual(0, self.run_it()[0])

    def test_all_that_is_wrong_is_said_at_once(self):
        (self.runtimes / "xess/libxess.dll").unlink()
        self.put(self.runtimes / "D3D12/D3D12Core.dll", image())
        self.put(self.build / "render.pack", b"x")
        self.refused("xess/libxess.dll is missing", "D3D12/D3D12Core.dll is not the version", "render.pack", libraries=True)

    def test_the_programs_belong_together_and_to_the_commit(self):
        for stamp, said in [("dev", "says no build"), ("0123456789ab-20261229120001", "of different builds")]:
            self.put(self.launcher, program(stamp))
            self.refused(said)
        for path in (self.launcher, self.build / "hustler.exe", self.build / "hustler_game.dll"):
            self.put(path, program("ffffffffffff-20261229120000"))
        self.refused("built from ffffffffffff")

    def test_a_library_a_new_windows_lacks_is_named(self):
        for library in ("VCRUNTIME140.dll", "MSVCP140.dll", "strange.dll"):
            self.put(self.build / "hustler_game.dll", program(imports=("KERNEL32.dll", library)))
            self.refused(f"hustler_game.dll needs {library}")
        self.put(self.build / "hustler_game.dll", program(imports=("d3d12.dll", "api-ms-win-crt-heap-l1-1-0.dll")))
        self.assertEqual(0, self.run_it("--rehearse")[0])

    def test_folders_of_the_builder_stay_out_of_a_public_archive(self):
        for path in (rb"C:\Users\Somebody\.cargo\registry", b"/home/somebody/work", rb"D:\src\some\crates\larp-core", b"D:/x/target/release/build/a/out",
                     rb"E:\y\launcher\src-tauri../../shaders", r"C:\Users\Somebody".encode("utf-16-le"), r"D:\src\crates\a".encode("utf-16-le")):
            self.put(self.build / "hustler_game.dll", program() + path)
            self.refused("names folders of the person who built it")
            self.assertEqual(0, self.run_it("--rehearse", "--private")[0])

    def test_symbols_come_only_with_a_diagnostic_archive(self):
        self.assertNotIn(".pdb", self.run_it("--rehearse")[1])
        code, said, _ = self.run_it("--rehearse", "--diagnostics")
        self.assertEqual(0, code)
        self.assertIn("hustler_game.pdb", said)
        self.assertIn("-windows-x64-diag.zip", said)

    def test_the_program_has_the_list_of_pipelines_of_its_source(self):
        self.assertIn(f"Without {PACKAGE.PIPELINES}", self.run_it("--rehearse")[1])
        packed = b"VICPSLZ1" + b"x" * 100
        self.source[PACKAGE.PIPELINES] = packed
        self.refused("hustler.exe was not built with")
        self.put(self.build / "hustler.exe", program() + packed)
        code, said, _ = self.run_it()
        self.assertEqual(0, code)
        self.assertNotIn("Without apps", said)
        self.assertEqual(2, len(list(self.out.iterdir())))
        shutil.rmtree(self.out)
        self.source[PACKAGE.PIPELINES] = b"something else"
        self.refused("is no packed list of pipelines")

    def test_only_versions_the_launcher_reads(self):
        for version in ("0.9.2-vh.2", "0.9.2-vh.1-rc12"):
            self.assertEqual(0, self.run_it("--rehearse", "--version", version)[0], version)
        for version in ("0.9", "0.9.2", "0.9.2-vh.0", "0.9.2-rc1", "../x", "0.9.2-vh.1-rc1a"):
            self.assertEqual(1, self.run_it("--rehearse", "--version", version)[0], version)

    def test_the_real_list_and_the_real_sums_fit_together(self):
        sums = PACKAGE.pinned((PACKAGE.REPO / PACKAGE.RUNTIMES).read_text())
        for path in self.listed:
            self.assertIn(path.lower(), sums)
        for path in PACKAGE.DOCUMENTS.values():
            self.assertTrue((PACKAGE.REPO / path).is_file(), path)
        for line in ("needed ../x", "needed C:/x", "wanted x", "needed a\\b", "needed"):
            with self.assertRaises(PACKAGE.Refused):
                PACKAGE.runtime_files(line)


if __name__ == "__main__":
    unittest.main()
