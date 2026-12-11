#!/usr/bin/env python3
"""Draws the pail in Pail's icon: assets/Pail.icon/Assets/pail.png.

    python3 scripts/icon/draw.py

Edit SPRITE or COLORS, run this, and package.sh compiles the new icon. Each character of SPRITE is
one square of the art, and "." is see-through. The background, its dark-mode look and the shadow
are in assets/Pail.icon/icon.json, which Icon Composer (in Xcode) opens.

Uses only Python's standard library.
"""
import struct
import zlib
from pathlib import Path

SPRITE = """
........wwwwww........
......ww......ww......
.....w..........w.....
....w....KKKK....w....
...w...KKWWSSKK...w...
...w..KWWSSSSSsK..w...
...w.KWSSSSSSSssK.w...
.KKKKKKKKKKKKKKKKKKKK.
.KHHRRRRRRRRRRRRRRRDK.
.KDDDDDDDDDDDDDDDDDDK.
.KKKKKKKKKKKKKKKKKKKK.
..KHHRRRRRRRRRRRRRDK..
..KHRRRRRRRYRRRRRRDK..
..KHRRRRRRYYYRRRRRDK..
..KHRRRRYYYYYYYRRRDK..
...KHRRRRYYYYYRRRDK...
...KHRRRRYYRYYRRRDK...
...KHRRRRYRRRYRRRDK...
...KHRRRRRRRRRRRRDK...
....KHRRRRRRRRRRDK....
....KKKKKKKKKKKKKK....
"""

COLORS = {
    "K": "3b1f1a",  # outline
    "R": "e8503a",  # the pail's plastic
    "H": "ff8a65",  # its lit edge
    "D": "b83226",  # its shaded edge
    "S": "f6d37a",  # sand
    "s": "d9a94e",  # sand in shade
    "W": "fde9a9",  # sand in light
    "w": "fff8ec",  # the handle
    "Y": "ffd84a",  # the star
}

CANVAS = 1024  # Icon Composer's canvas, in points
SQUARE = 32  # points per square of the art

OUT = Path(__file__).resolve().parents[2] / "assets/Pail.icon/Assets/pail.png"


def png(width, height, rows):
    """Encodes 8-bit RGBA rows as a PNG."""

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    pixels = zlib.compress(b"".join(b"\0" + bytes(row) for row in rows), 9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", pixels) + chunk(b"IEND", b"")


def draw():
    grid = SPRITE.strip("\n").split("\n")
    width, height = len(grid[0]), len(grid)
    assert all(len(line) == width for line in grid), "every line of SPRITE needs the same length"
    left, top = (CANVAS - width * SQUARE) // 2, (CANVAS - height * SQUARE) // 2
    rows = [bytearray(CANVAS * 4) for _ in range(CANVAS)]
    for gy, line in enumerate(grid):
        for gx, ch in enumerate(line):
            if ch == ".":
                continue
            color = bytes.fromhex(COLORS[ch]) + b"\xff"
            x = left + gx * SQUARE
            for y in range(top + gy * SQUARE, top + (gy + 1) * SQUARE):
                rows[y][x * 4:(x + SQUARE) * 4] = color * SQUARE
    return png(CANVAS, CANVAS, rows)


if __name__ == "__main__":
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(draw())
    print(f"Drew {OUT}")
