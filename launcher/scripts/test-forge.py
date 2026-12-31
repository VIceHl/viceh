#!/usr/bin/env python3
"""A forge on this machine that offers later versions of a release, to try the launcher's updates.

    cargo tauri build --features test-forge      a launcher that asks this forge and no other
    python test-forge.py viceh-0.9.2-vh.1-rc1-windows-x64.zip 0.9.2-vh.1-rc2 0.9.2-vh.1-rc3 --launcher viceh-launcher.exe

Each version is the given archive with its version and its build ID written over, so nothing is built twice. Only the last
eight letters of the version may differ, and not its length. While it runs, `list 0.9.2-vh.1-rc2` offers only that version, `list` offers all, `down`
answers with an error and `up` works again.
"""
import argparse, hashlib, http.server, io, json, re, sys, threading, zipfile

PORT = 8791
PAGE = "/VIceH/viceh/releases"
STAMP = re.compile(rb"VODKA-BUILD-ID:([0-9a-f]{12}-\d{14});")


def later(archive, old, new, number, launcher):
    """The archive as `new`. Returns it and its build ID."""
    if len(old) != len(new) or old[:-8] != new[:-8]:
        sys.exit(f"{new} differs from {old} in more than its last eight letters, so it cannot be written over it")
    source, out = zipfile.ZipFile(archive), io.BytesIO()
    held = {name: source.read(name) for name in source.namelist()}
    if launcher:
        held["viceh-launcher.exe"] = launcher
    game = STAMP.search(held["hustler.exe"])
    if not game:
        sys.exit("hustler.exe has no build ID. Build it with VODKA_BUILD_ID set")
    fresh = f"{number:012x}-209901010000{number:02}".encode()
    ids = {found.group(1) for data in (held["hustler.exe"], held["viceh-launcher.exe"]) if (found := STAMP.search(data))}
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as target:
        for name, data in held.items():
            if name in ("hustler.exe", "hustler_game.dll", "viceh-launcher.exe"):
                for build in ids:
                    # A comparison with the ID is made of its first and last sixteen bytes in the program itself.
                    data = data.replace(build, fresh).replace(build[:16], fresh[:16]).replace(build[-16:], fresh[-16:])
                if name == "viceh-launcher.exe":
                    if old.encode() not in data:
                        sys.exit(f"The launcher is not {old}")
                    # A comparison with the version is made of pieces of eight bytes in the program itself.
                    for text in ("ascii", "utf-16le"):
                        data = data.replace(old[-8:].encode(text), new[-8:].encode(text))
            target.writestr(name, data)
    return out.getvalue(), fresh.decode()


def main():
    parse = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parse.add_argument("archive")
    parse.add_argument("versions", nargs="+")
    parse.add_argument("--launcher", help="the launcher built with test-forge, if the archive holds another one")
    options = parse.parse_args()
    named = re.search(r"viceh-(.+)-windows-x64\.zip$", options.archive)
    if not named:
        sys.exit("The archive must be named viceh-VERSION-windows-x64.zip")
    launcher = open(options.launcher, "rb").read() if options.launcher else None
    if b"127.0.0.1:8791" not in (launcher or zipfile.ZipFile(options.archive).read("viceh-launcher.exe")):
        sys.exit("This launcher asks the real forge. Build one with --features test-forge")
    files, releases = {}, {}
    for number, version in enumerate(options.versions, 1):
        data, build = later(options.archive, named[1], version, number, launcher)
        tag, name = f"v{version}", f"viceh-{version}-windows-x64.zip"
        line = f"{hashlib.sha256(data).hexdigest()}  {name}\n"
        files[f"{PAGE}/download/{tag}/{name}"] = data
        files[f"{PAGE}/download/{tag}/{name}.sha256"] = line.encode()
        releases[version] = {
            "tag_name": tag, "prerelease": "-rc" in version, "published_at": f"2099-01-{number:02}T00:00:00Z",
            "body": f"Shorter waits when you enter a new part of the city ({version}, a test).\n\n{line}",
            "assets": [{"name": n, "size": s, "browser_download_url": f"http://127.0.0.1:{PORT}{PAGE}/download/{tag}/{n}"}
                       for n, s in ((name, len(data)), (name + ".sha256", len(line)))],
        }
        print(f"{version}: game build {build}, {len(data) / 1e6:.0f} MB")
    offered, down = set(releases), False

    class Forge(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            path = self.path.split("?")[0]
            if path == "/api/v1/repos/VIceH/viceh/releases":
                body = json.dumps([r for v, r in releases.items() if v in offered]).encode()
            else:
                body = files.get(path)
            self.send_response(503 if down else 200 if body is not None else 404)
            body = b"" if down or body is None else body
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Forge)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print(f"Offered on 127.0.0.1:{PORT}. Commands: list [VERSION...], down, up, quit")
    for line in sys.stdin:
        command, *rest = line.split() or [""]
        if command == "quit":
            break
        if command == "list" and all(v in releases for v in rest):
            offered = set(rest or releases)
            print("offered:", ", ".join(sorted(offered)))
        elif command in ("down", "up"):
            down = command == "down"
            print(command)
        elif command:
            print("list [VERSION...], down, up, quit")


main()
