#!/usr/bin/env python3
"""Render docs/sumzero-channel-ui.png and docs/sumzero-bus-ui.png from the editor code. Needs no window or GPU.

    python3 tools/render_ui.py            # the two README screenshots
    python3 tools/render_ui.py --all DIR  # those plus the Clean and clip states, into DIR
"""
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def png(ppm: bytes) -> bytes:
    _, size, _, rgb = ppm.split(b"\n", 3)
    w, h = map(int, size.split())
    rows = b"".join(b"\0" + rgb[y * w * 3 : (y + 1) * w * 3] for y in range(h))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    head = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


extra = pathlib.Path(sys.argv[2]) if sys.argv[1:2] == ["--all"] else None
with tempfile.TemporaryDirectory() as tmp:
    subprocess.run(
        ["cargo", "test", "--lib", "--", "--ignored", "--exact", "editor::render::render_screenshots"],
        cwd=ROOT,
        env={**os.environ, "UI_RENDER_DIR": tmp},
        check=True,
    )
    for f in sorted(pathlib.Path(tmp).glob("*.ppm")):
        if extra or f.stem in ("sumzero-channel-ui", "sumzero-bus-ui"):
            out = (extra or ROOT / "docs") / f"{f.stem}.png"
            out.write_bytes(png(f.read_bytes()))
            print(out)
