"""Generates the textures of the practice-mode tools, the barrier block and the rulebook.

Outputs:
  assets/graphics/base_textures/blocks/Barrier.png        clear 16x16 texture (the block is invisible)
  assets/graphics/base_textures/items/Barrier.png         16x16 item icon
  assets/graphics/base_textures/items/BreakAccessTool.png 16x16 item icon
  assets/graphics/base_textures/items/PutAccessTool.png   16x16 item icon
  assets/graphics/base_textures/items/Rulebook.png        16x16 item icon

It needs only the Python standard library (it writes the PNG files itself), so it runs anywhere:
  python3 tools/assetgen/generate_practice.py
  just assetgen run practice
"""

import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TEXTURES = ROOT / "assets/graphics/base_textures"
OUTPUTS = {
    "barrier_block": TEXTURES / "blocks/Barrier.png",
    "barrier_item": TEXTURES / "items/Barrier.png",
    "break_tool": TEXTURES / "items/BreakAccessTool.png",
    "put_tool": TEXTURES / "items/PutAccessTool.png",
    "rulebook": TEXTURES / "items/Rulebook.png",
}


def write_png(path, pixels, width=16, height=16):
    """Writes `pixels` (RGBA tuples, row by row) as a PNG, with no dependency."""
    rows = []
    for y in range(height):
        row = bytearray([0])
        for x in range(width):
            row.extend(pixels[y * width + x])
        rows.append(bytes(row))
    raw = b"".join(rows)

    def chunk(kind, data):
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
        )

    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(png)


def canvas():
    return [(0, 0, 0, 0)] * (16 * 16)


def put(pixels, x, y, color):
    if 0 <= x < 16 and 0 <= y < 16:
        pixels[y * 16 + x] = color


def rect(pixels, x0, y0, x1, y1, color):
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            put(pixels, x, y, color)


def line(pixels, x0, y0, x1, y1, color, thick=1):
    steps = max(abs(x1 - x0), abs(y1 - y0), 1)
    for i in range(steps + 1):
        x = round(x0 + (x1 - x0) * i / steps)
        y = round(y0 + (y1 - y0) * i / steps)
        for dx in range(thick):
            for dy in range(thick):
                put(pixels, x + dx, y + dy, color)


def barrier_block():
    """Nothing: the barrier is invisible. A client shows it while its player holds one."""
    return canvas()


def barrier_item():
    """A cyan glass cube, its edges bright and its faces nearly clear."""
    pixels = canvas()
    edge = (92, 210, 245, 255)
    edge_dark = (44, 140, 178, 255)
    glass = (130, 225, 255, 70)
    rect(pixels, 3, 3, 12, 12, glass)
    for x in range(3, 13):
        put(pixels, x, 3, edge)
        put(pixels, x, 12, edge_dark)
    for y in range(3, 13):
        put(pixels, 3, y, edge)
        put(pixels, 12, y, edge_dark)
    # a diagonal shine across the front
    line(pixels, 5, 9, 8, 6, (225, 248, 255, 210))
    line(pixels, 6, 10, 9, 7, (200, 240, 255, 160))
    return pixels


def break_tool():
    """A pickaxe with a red head and a cracked block it can break."""
    pixels = canvas()
    handle = (150, 104, 58, 255)
    handle_dark = (104, 70, 36, 255)
    head = (232, 72, 58, 255)
    head_dark = (158, 40, 32, 255)
    shine = (255, 150, 120, 255)
    line(pixels, 3, 13, 10, 6, handle, 2)
    line(pixels, 3, 14, 10, 7, handle_dark, 1)
    # the head curves across the top right
    for i in range(6):
        put(pixels, 6 + i, 3 + (i if i < 3 else 5 - i), head)
        put(pixels, 6 + i, 4 + (i if i < 3 else 5 - i), head_dark)
    line(pixels, 7, 4, 10, 3, shine)
    line(pixels, 11, 4, 12, 7, head)
    # the crack on the block at the bottom right
    line(pixels, 12, 13, 14, 11, (255, 230, 200, 255))
    put(pixels, 13, 13, (255, 230, 200, 255))
    put(pixels, 14, 14, (255, 230, 200, 255))
    return pixels


def put_tool():
    """A green block with a plus: putting a block on a marked one."""
    pixels = canvas()
    block = (64, 168, 84, 255)
    block_dark = (38, 112, 56, 255)
    block_light = (132, 214, 130, 255)
    plus = (235, 255, 225, 255)
    rect(pixels, 2, 7, 9, 14, block)
    for x in range(2, 10):
        put(pixels, x, 7, block_light)
        put(pixels, x, 14, block_dark)
    for y in range(7, 15):
        put(pixels, 2, y, block_dark)
        put(pixels, 9, y, block_dark)
    # the green plus above the block
    rect(pixels, 10, 4, 13, 6, plus)
    rect(pixels, 11, 2, 12, 8, plus)
    put(pixels, 11, 5, (170, 230, 170, 255))
    put(pixels, 12, 5, (170, 230, 170, 255))
    return pixels


def rulebook():
    """A violet book with a golden R on its cover."""
    pixels = canvas()
    cover = (106, 74, 176, 255)
    cover_dark = (66, 44, 118, 255)
    cover_light = (148, 112, 216, 255)
    pages = (236, 224, 190, 255)
    gold = (246, 204, 96, 255)
    rect(pixels, 3, 2, 12, 13, cover)
    for x in range(3, 13):
        put(pixels, x, 2, cover_light)
        put(pixels, x, 13, cover_dark)
    for y in range(2, 14):
        put(pixels, 3, y, cover_dark)
        put(pixels, 12, y, cover_dark)
    rect(pixels, 4, 3, 4, 12, cover_dark)  # the spine
    rect(pixels, 12, 4, 13, 5, pages)  # the page edges
    rect(pixels, 10, 4, 10, 11, gold)  # the R
    rect(pixels, 10, 4, 11, 4, gold)
    put(pixels, 11, 5, gold)
    put(pixels, 11, 6, gold)
    rect(pixels, 10, 7, 11, 7, gold)
    line(pixels, 11, 8, 12, 11, gold)
    return pixels


def main():
    write_png(OUTPUTS["barrier_block"], barrier_block())
    write_png(OUTPUTS["barrier_item"], barrier_item())
    write_png(OUTPUTS["break_tool"], break_tool())
    write_png(OUTPUTS["put_tool"], put_tool())
    write_png(OUTPUTS["rulebook"], rulebook())
    for path in OUTPUTS.values():
        print(f"wrote {path.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
