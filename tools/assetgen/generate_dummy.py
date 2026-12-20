"""Generates the assets of the configurable dummy block: its block and item textures, and the
keyframes of its six looping animations.

Outputs:
  assets/graphics/base_textures/blocks/Dummy.png   16x16 pedestal of the dummy block
  assets/graphics/base_textures/items/Dummy.png    16x16 item icon
  assets/graphics/dummy/animations.ron             keyframes read by crates/client/src/world/dummy.rs

It needs only the Python standard library (it writes the PNG files itself), so it runs anywhere:
  python3 tools/assetgen/generate_dummy.py
  just assetgen run dummy
"""

import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BLOCK_TEXTURE = ROOT / "assets/graphics/base_textures/blocks/Dummy.png"
ITEM_TEXTURE = ROOT / "assets/graphics/base_textures/items/Dummy.png"
ANIMATIONS = ROOT / "assets/graphics/dummy/animations.ron"


def write_png(path, pixels, width=16, height=16):
    """Writes `pixels` (a list of RGBA tuples, row by row) as a PNG, with no dependency."""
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


def draw_block_texture():
    """A little wooden pedestal with a brass rim and a red cushion."""
    wood = (138, 99, 56, 255)
    wood_dark = (94, 64, 34, 255)
    wood_light = (174, 128, 74, 255)
    brass = (224, 178, 80, 255)
    brass_dark = (160, 118, 46, 255)
    cloth = (196, 64, 52, 255)
    cloth_dark = (160, 44, 36, 255)
    pixels = canvas()
    for y in range(2, 14):
        for x in range(2, 14):
            edge = x in (2, 13) or y in (2, 13)
            grain = (x * 7 + y * 13) % 5
            color = wood_dark if edge else (wood_light if grain == 0 else wood)
            put(pixels, x, y, color)
    for x in range(2, 14):
        put(pixels, x, 2, brass)
        put(pixels, x, 3, brass_dark)
        put(pixels, x, 13, wood_dark)
    for y in range(2, 14):
        put(pixels, 2, y, brass_dark)
        put(pixels, 13, y, brass_dark)
    for y in range(6, 10):
        for x in range(5, 11):
            put(pixels, x, y, cloth if (x + y) % 3 else cloth_dark)
    write_png(BLOCK_TEXTURE, pixels)


def draw_item_texture():
    """A tiny figure on its pedestal for the inventory."""
    pixels = canvas()

    def rect(x0, y0, x1, y1, color):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                put(pixels, x, y, color)

    rect(3, 13, 12, 14, (94, 64, 34, 255))
    rect(4, 12, 11, 12, (224, 178, 80, 255))
    rect(5, 8, 10, 11, (196, 64, 52, 255))
    rect(6, 3, 9, 7, (226, 196, 162, 255))
    rect(6, 3, 9, 4, (70, 48, 34, 255))
    put(pixels, 6, 5, (34, 28, 24, 255))
    put(pixels, 9, 5, (34, 28, 24, 255))
    rect(4, 8, 4, 10, (226, 196, 162, 255))
    rect(11, 8, 11, 10, (226, 196, 162, 255))
    write_png(ITEM_TEXTURE, pixels)


def key(t, head=(0.0, 0.0, 0.0), torso=(0.0, 0.0, 0.0), right_arm=(0.0, 0.0, 0.0),
        left_arm=(0.0, 0.0, 0.0), right_leg=(0.0, 0.0, 0.0), left_leg=(0.0, 0.0, 0.0),
        body_yaw=0.0, body_pitch=0.0):
    return {
        "t": t,
        "head": head,
        "torso": torso,
        "right_arm": right_arm,
        "left_arm": left_arm,
        "right_leg": right_leg,
        "left_leg": left_leg,
        "body_yaw": body_yaw,
        "body_pitch": body_pitch,
    }


def animations():
    """The six clips, each looping over its duration. Angles are in radians, as `Pose`."""
    clips = {}

    # Idle: breathing and a small sway of the arms.
    idle_keys = []
    for i in range(9):
        t = 4.0 * i / 8.0
        wave = math.sin(t / 4.0 * math.tau)
        idle_keys.append(key(
            t,
            head=(0.03 * wave, 0.08 * wave, 0.0),
            torso=(0.02 * wave, 0.0, 0.0),
            right_arm=(0.05 * wave, 0.0, 0.05 + 0.04 * wave),
            left_arm=(-0.05 * wave, 0.0, -0.05 - 0.04 * wave),
        ))
    clips["idle"] = (4.0, idle_keys)

    # Wave: the right arm raised overhead, waving side to side.
    wave_keys = []
    for i in range(17):
        t = 2.0 * i / 16.0
        swing = math.sin(t / 2.0 * math.tau * 2.0)
        wave_keys.append(key(
            t,
            head=(0.0, 0.12, 0.0),
            torso=(0.0, 0.05 * swing, 0.0),
            right_arm=(-2.65, 0.0, 0.35 * swing),
            left_arm=(0.05, 0.0, -0.06),
            body_yaw=0.05 * swing,
        ))
    clips["wave"] = (2.0, wave_keys)

    # Bow: bend forward from the waist, hold, then stand up.
    clips["bow"] = (3.0, [
        key(0.0),
        key(0.8, head=(0.25, 0.0, 0.0), torso=(-0.55, 0.0, 0.0),
            right_arm=(0.9, 0.0, 0.1), left_arm=(0.9, 0.0, -0.1),
            right_leg=(0.08, 0.0, 0.0), left_leg=(0.08, 0.0, 0.0)),
        key(1.8, head=(0.3, 0.0, 0.0), torso=(-0.6, 0.0, 0.0),
            right_arm=(1.0, 0.0, 0.1), left_arm=(1.0, 0.0, -0.1),
            right_leg=(0.1, 0.0, 0.0), left_leg=(0.1, 0.0, 0.0)),
        key(2.6, head=(0.0, 0.0, 0.0), torso=(0.05, 0.0, 0.0),
            right_arm=(0.0, 0.0, 0.05), left_arm=(0.0, 0.0, -0.05)),
        key(3.0),
    ])

    # Cheer: both arms overhead, pumping with a little twist.
    cheer_keys = []
    for i in range(13):
        t = 2.0 * i / 12.0
        pump = math.sin(t / 2.0 * math.tau * 2.0)
        cheer_keys.append(key(
            t,
            head=(-0.2, 0.0, 0.0),
            torso=(0.05 * pump, 0.12 * pump, 0.0),
            right_arm=(-2.75, 0.0, 0.3 + 0.12 * pump),
            left_arm=(-2.75, 0.0, -0.3 - 0.12 * pump),
            right_leg=(0.05 * pump, 0.0, 0.03),
            left_leg=(-0.05 * pump, 0.0, -0.03),
            body_yaw=0.08 * pump,
        ))
    clips["cheer"] = (2.0, cheer_keys)

    # Dance: sway the hips and swing the arms opposite ways.
    dance_keys = []
    for i in range(17):
        t = 2.4 * i / 16.0
        sway = math.sin(t / 2.4 * math.tau * 2.0)
        turn = math.cos(t / 2.4 * math.tau * 2.0)
        dance_keys.append(key(
            t,
            head=(0.05 * turn, 0.35 * sway, 0.0),
            torso=(0.05, 0.25 * turn, 0.08 * sway),
            right_arm=(-1.2 + 0.9 * sway, 0.0, 0.35 + 0.25 * turn),
            left_arm=(-1.2 - 0.9 * sway, 0.0, -0.35 + 0.25 * turn),
            right_leg=(0.25 * sway, 0.0, 0.08),
            left_leg=(-0.25 * sway, 0.0, -0.08),
            body_yaw=0.55 * sway,
        ))
    clips["dance"] = (2.4, dance_keys)

    # Point: stretch the right arm out ahead, toward what it points at.
    clips["point"] = (3.0, [
        key(0.0),
        key(0.4, head=(0.0, -0.15, 0.0), torso=(0.0, -0.1, 0.0),
            right_arm=(1.5, 0.0, 0.05), left_arm=(0.0, 0.0, -0.05)),
        key(2.2, head=(0.0, -0.15, 0.0), torso=(0.0, -0.1, 0.0),
            right_arm=(1.52, 0.0, 0.05), left_arm=(0.0, 0.0, -0.05)),
        key(2.7, head=(0.0, 0.0, 0.0), torso=(0.0, 0.0, 0.0),
            right_arm=(0.1, 0.0, 0.05), left_arm=(0.0, 0.0, -0.05)),
        key(3.0),
    ])
    return clips


def write_animations():
    def vec(values):
        return "(" + ", ".join(f"{v:.4f}" for v in values) + ")"

    lines = [
        "// Keyframes of the six dummy animations, drawn by tools/assetgen/generate_dummy.py.",
        "// Angles are radians, as `Pose`: each joint (x, y, z) and the yaw and pitch of the body.",
        "(",
        "    animations: {",
    ]
    for name, (duration, keys) in animations().items():
        lines.append(f'        "{name}": (')
        lines.append(f"            duration: {duration:.4f},")
        lines.append("            keys: [")
        for frame in keys:
            lines.append("                (")
            lines.append(f"                    t: {frame['t']:.4f},")
            for field in ("head", "torso", "right_arm", "left_arm", "right_leg", "left_leg"):
                lines.append(f"                    {field}: {vec(frame[field])},")
            lines.append(f"                    body_yaw: {frame['body_yaw']:.4f},")
            lines.append(f"                    body_pitch: {frame['body_pitch']:.4f},")
            lines.append("                ),")
        lines.append("            ],")
        lines.append("        ),")
    lines += ["    },", ")", ""]
    ANIMATIONS.parent.mkdir(parents=True, exist_ok=True)
    ANIMATIONS.write_text("\n".join(lines))


def main():
    draw_block_texture()
    draw_item_texture()
    write_animations()
    print(f"Wrote {BLOCK_TEXTURE.relative_to(ROOT)}")
    print(f"Wrote {ITEM_TEXTURE.relative_to(ROOT)}")
    print(f"Wrote {ANIMATIONS.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
