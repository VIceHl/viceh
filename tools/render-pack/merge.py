"""Adds what a run of the PC renderer met to the lists of a VODKA cache.

    python merge.py <VODKA cache>/pipelines <PC renderer cache>/pipelines/pc <out folder>
"""
import struct
import sys
from pathlib import Path


def records(path: Path, tag: bytes) -> list[bytes]:
    data = path.read_bytes() if path.is_file() else tag
    if data[:8] != tag:
        raise SystemExit(f"{path} does not begin with {tag!r}")
    at, out = 8, []
    while at + 4 <= len(data):
        (size,) = struct.unpack_from("<I", data, at)
        if at + 4 + size > len(data):
            break  # cut short by the end of a run
        out.append(data[at + 4 : at + 4 + size])
        at += 4 + size
    return out


vodka, own, out = map(Path, sys.argv[1:4])
for first, more, tag, name in (
    ("created-shaders.bin", "programs-wanted.bin", b"VICPSHD1", "shaders.bin"),
    ("created-pipelines.bin", "created.bin", b"VICPSOS1", "render.pipelines"),
):
    known = records(vodka / first, tag)
    seen = set(known)
    new = [r for r in records(own / more, tag) if r not in seen]
    (out / name).write_bytes(tag + b"".join(struct.pack("<I", len(r)) + r for r in known + new))
    print(f"{name}: {len(known)} and {len(new)} new")
