#!/usr/bin/env python3
"""Looks for faults in the sound as Windows was given it.

The game writes `sound-device.bin` with VICEH_SOUND_DEVICE=<folder>; crates/hustler-sound/src/device.rs says what is in it.

    viceh_sound_gaps.py FILE [FILE ...]      a line for each kind of fault
    viceh_sound_gaps.py --wav OUT.wav FILE   the same, and the sound to listen to
    viceh_sound_gaps.py --check              looks whether it finds the faults it puts into a sound itself

Kinds: a channel got nothing; a block was not written down (the disk was slow, no fault of the sound); silence between sound, that begins and ends
from one sample to the next; a block given again; a jump, a step from one sample to the next far above those beside it. Music has steep places of its
own, so jumps are only worth something against another recording of the same way: at the seams of the mixer's steps (256 samples) a fault of ours
stands out over the other 255 places.
"""
import argparse
import struct
import sys
import wave

import numpy as np

HEAD = struct.Struct("<8sQIIII")
RATE = 48000
STEP = 256


def blocks(data):
    at = 0
    while at + HEAD.size <= len(data):
        mark, ns, store, channels, left, right = HEAD.unpack_from(data, at)
        if mark != b"VHSOUND1":
            raise ValueError(f"no block at byte {at}")
        at += HEAD.size
        if at + left + right > len(data):
            return  # (the game ended while it was written)
        yield ns, store, channels >> 16, channels & 0xFFFF, np.frombuffer(data, "<f4", left // 4, at), np.frombuffer(data, "<f4", right // 4, at + left)
        at += left + right


def jumps(x):
    """Where a step is over four times the largest of the 32 on either side, and can be heard."""
    d = np.abs(np.diff(x))
    if len(d) < 65:
        return np.zeros(0, int)
    windows = np.lib.stride_tricks.sliding_window_view(d, 32).max(axis=1)
    middle = d[32:-32]
    beside = np.maximum(windows[: len(middle)], windows[33 : 33 + len(middle)])
    return np.flatnonzero((middle > 4 * beside) & (middle > 0.004)) + 33


def silences(x):
    """Stretches of 32 zeros and more that a sound falls into, or comes out of, without fading."""
    zero = np.concatenate(([False], x == 0, [False]))
    edges = np.flatnonzero(zero[1:] != zero[:-1]).reshape(-1, 2)
    return [(a, b) for a, b in edges if b - a >= 32 and a > 0 and b < len(x) and max(abs(x[a - 1]), abs(x[b])) > 0.004]


def look(data):
    all_ = list(blocks(data))
    out = {"blocks": len(all_), "nothing": 0, "missing": 0, "again": 0, "silences": 0, "jumps": 0, "at a step": 0.0, "least": 0.0, "loud": 0.0}
    if not all_:
        return out, np.zeros((0, 2), "<f4")
    out["nothing"] = sum(b[3] < b[2] for b in all_)
    whole = [b for b in all_ if len(b[4]) and len(b[4]) == len(b[5])]
    out["least"] = min((b[1] / 4 - len(b[4]) for b in whole), default=0) / RATE * 1000
    # The blocks' times against their sound: what is over 100 ms ahead was not written down.
    for a, b in zip(all_, all_[1:]):
        out["missing"] += (b[0] - a[0]) / 1e6 > 100
    for side in (4, 5):
        kept = []
        for b in whole:
            if np.abs(b[side]).max() > 0.001 and any(np.array_equal(b[side], k) for k in kept):
                out["again"] += 1
            kept = [*kept[-7:], b[side]]
    sound = np.stack([np.concatenate([b[side] for b in whole]) if whole else np.zeros(0, "<f4") for side in (4, 5)], axis=1)
    if len(sound):
        out["loud"] = float(np.sqrt(np.mean(np.square(sound, dtype=np.float64))))
        found = [jumps(sound[:, side]) for side in (0, 1)]
        out["jumps"] = sum(map(len, found))
        places = np.bincount(np.concatenate(found) % STEP, minlength=STEP)
        out["at a step"] = int(places.max())
        out["silences"] = sum(len(silences(sound[:, side])) for side in (0, 1))
    return out, sound


def line(name, o, seconds):
    return (
        f"{name}: {o['blocks']} blocks, {seconds:.1f} s of sound, loudness {o['loud']:.4f}; {o['nothing']} without all channels, {o['silences']} hard silences, "
        f"{o['again']} given again, {o['jumps']} jumps, {o['at a step']} of them at the most frequent place of a step; "
        f"{o['least']:.1f} ms left at the least; {o['missing']} holes in the file"
    )


def check():
    rng = np.random.default_rng(1)
    t = np.arange(RATE * 4)
    # A sound of tones and a little noise, as music is; no fault in it.
    good = (0.2 * np.sin(t * 0.031) + 0.1 * np.sin(t * 0.17 + 1) + 0.002 * rng.standard_normal(len(t))).astype("<f4")

    def pack(x, given=8, only=lambda n: True):
        out = b""
        for n, at in enumerate(range(0, len(x), 480)):
            if only(n):
                part = x[at : at + 480].tobytes()
                out += HEAD.pack(b"VHSOUND1", n * 10_000_000, 4 * 700, 8 << 16 | (given if n == 7 else 8), len(part), len(part)) + part + part
        return out

    def found(**kw):
        o, _ = look(pack(**kw))
        return {k: o[k] for k in ("nothing", "missing", "again", "silences", "jumps")}

    none = {"nothing": 0, "missing": 0, "again": 0, "silences": 0, "jumps": 0}
    assert found(x=good) == none, found(x=good)
    assert found(x=good, given=7) == {**none, "nothing": 1}
    assert found(x=good, only=lambda n: not 50 <= n < 65)["missing"] == 1
    hole = good.copy()
    hole[25600 : 25600 + 256] = 0
    assert found(x=hole)["silences"] == 2, "one on each side"
    twice = good.copy()
    twice[48000:48480] = twice[47520:48000]
    assert found(x=twice)["again"] == 2
    steps = good.copy()
    for n in range(40, 60):
        steps[n * STEP :] += 0.15 * (-1) ** n
    o, _ = look(pack(steps))
    assert o["jumps"] >= 30 and o["at a step"] >= 30, o
    assert look(pack(good)[:-5])[0]["blocks"] == 399, "a block cut off is left out"
    print("all faults found, none where there is none")


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("files", nargs="*")
    args.add_argument("--wav")
    args.add_argument("--check", action="store_true")
    a = args.parse_args()
    if a.check:
        return check()
    if not a.files or (a.wav and len(a.files) != 1):
        args.error("one file for --wav, one or more without")
    for name in a.files:
        with open(name, "rb") as f:
            o, sound = look(f.read())
        print(line(name, o, len(sound) / RATE))
        if a.wav:
            with wave.open(a.wav, "wb") as w:
                w.setnchannels(2), w.setsampwidth(2), w.setframerate(RATE)
                w.writeframes((np.clip(sound, -1, 1) * 32767).astype("<i2").tobytes())


if __name__ == "__main__":
    sys.exit(main())
