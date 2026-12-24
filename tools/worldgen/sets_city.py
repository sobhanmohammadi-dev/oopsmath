#!/usr/bin/env python3
"""Builds Sets City, the math game's world, as assets/content/world.plan.json.

The plan holds the Sets City academy: a 5x5 grid of rooms around a central hall, 23 rooms of
the set-theory course in one path, a graduation hall and a gallery. Every room is one stage
with its own brief panel, dummy, supplies, green trays and completion rule. A closed barrier
door separates each stage from the next: completing a stage destroys its door and opens the
way forward. The graduation hall opens the east gate of the academy into the city.

The city around the academy has a ring road, a plaza with a fountain and market stalls,
houses, trees, lamps and dummies. A wall with barrier-block gates surrounds the city, and
grass terrain with hills, ponds and forests reaches far past the wall, so no void shows from
inside the city. All texts of the dummies and panels are in English, French, Portuguese,
Persian and Arabic; the translations are in sets_city_i18n.json (translate_sets_city.py).

Run from the repository root:
    python3 tools/worldgen/sets_city.py
"""

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
from sets_city_texts import EN

OUT = ROOT / "assets/content/world.plan.json"
I18N_FILE = HERE / "sets_city_i18n.json"
I18N = json.loads(I18N_FILE.read_text(encoding="utf-8")) if I18N_FILE.exists() else {}

LANGUAGES = ("en", "fr", "pt", "fa", "ar")
DUMMY_TEXT_LIMIT = 200
PANEL_TEXT_LIMIT = 2000
RULE_SOURCE_LIMIT = 3900
MAX_RULES = 256
MAX_ACCESS = 4096

# The 5x5 grid of the academy: cell (c, r) spans X(c)..X(c)+23, Z(r)..Z(r)+23, with walls in
# the two cells after it. The path visits 23 stage rooms, then the graduation hall and gallery.
CELL = 26
def X(c):
    return -65 + CELL * c

def Z(r):
    return -65 + CELL * r

PATH = [
    (2, 2), (3, 2), (4, 2), (4, 3), (4, 4), (3, 4), (3, 3), (2, 3), (2, 4), (1, 4),
    (0, 4), (0, 3), (1, 3), (1, 2), (0, 2), (0, 1), (0, 0), (1, 0), (1, 1), (2, 1),
    (2, 0), (3, 0), (4, 0), (4, 1), (3, 1),
]
ACADEMY = (-67, -67, 64, 64)  # x1, z1, x2, z2 of the academy buildings
CITY_WALL = 150
TERRAIN = 512

boxes = []
blocks = []
dummies = []
breakable = set()
placeable = set()
rules = []
used_text_keys = set()


# ---------------------------------------------------------------------------
# Plan writers.

def box(x1, y1, z1, x2, y2, z2, block_name):
    """Appends a box, cut into pieces of at most 120 blocks on a side (plan limit is 128)."""
    xa, xb = min(x1, x2), max(x1, x2)
    ya, yb = min(y1, y2), max(y1, y2)
    za, zb = min(z1, z2), max(z1, z2)
    for sx in range(xa, xb + 1, 120):
        for sy in range(ya, yb + 1, 120):
            for sz in range(za, zb + 1, 120):
                boxes.append(
                    {
                        "from": [sx, sy, sz],
                        "to": [min(sx + 119, xb), min(sy + 119, yb), min(sz + 119, zb)],
                        "block": block_name,
                    }
                )


def block(x, y, z, name):
    blocks.append({"at": [x, y, z], "block": name})


def make_box(x1, y1, z1, x2, y2, z2):
    return ((min(x1, x2), min(y1, y2), min(z1, z2)), (max(x1, x2), max(y1, y2), max(z1, z2)))


def count(box_, name):
    (ax, ay, az), (bx, by, bz) = box_
    return f'blocks.count({ax}, {ay}, {az}, {bx}, {by}, {bz}, "{name}")'


def inside(box_):
    (ax, ay, az), (bx, by, bz) = box_
    return f"player.inside({ax}, {ay}, {az}, {bx}, {by}, {bz})"


def destroy(box_):
    (ax, ay, az), (bx, by, bz) = box_
    return f"block.destroy({ax}, {ay}, {az}, {bx}, {by}, {bz})"


def is_at(pos, name):
    return f'block.is({pos[0]}, {pos[1]}, {pos[2]}, "{name}")'


def put_air(pos):
    return f'block.put({pos[0]}, {pos[1]}, {pos[2]}, "air")'


def put_at(pos, name):
    return f'block.put({pos[0]}, {pos[1]}, {pos[2]}, "{name}")'


# ---------------------------------------------------------------------------
# Texts.

def text_of(key, language):
    used_text_keys.add(key)
    if language == "en":
        return EN[key]
    value = I18N.get(key, {}).get(language)
    return value if value else EN[key]


def rasa_escape(value):
    return (
        value.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("\n", "\\n")
        .replace("\t", " ")
        .replace("\r", "")
    )


def rasa_texts(key):
    parts = []
    for language in LANGUAGES:
        value = text_of(key, language)
        if len(value) > PANEL_TEXT_LIMIT:
            raise SystemExit(f"Panel text {key} ({language}) is over {PANEL_TEXT_LIMIT} chars")
        parts.append(f'{language}: "{rasa_escape(value)}"')
    return "{" + ", ".join(parts) + "}"


def big(title_key, body_key, button_key="btn_got"):
    return f"panel.big({rasa_texts(title_key)}, {rasa_texts(body_key)}, {rasa_texts(button_key)})"


def small(key, seconds=6):
    return f"panel.small({rasa_texts(key)}, {seconds})"


def add_rule(rule_id, name, condition, actions):
    source = f"if {condition}: " + "; ".join(actions)
    if len(source) > RULE_SOURCE_LIMIT:
        raise SystemExit(
            f"Rule {rule_id} is too long: {len(source)} > {RULE_SOURCE_LIMIT}\n{source}"
        )
    if any(rule["id"] == rule_id for rule in rules):
        raise SystemExit(f"Rule id twice: {rule_id}")
    rules.append({"id": rule_id, "name": name, "source": source, "enabled": True})


def add_dummy(x, y, z, skin, animation, key):
    texts = {}
    for language in LANGUAGES:
        value = text_of(key, language)
        if len(value) > DUMMY_TEXT_LIMIT:
            raise SystemExit(f"Dummy text {key} ({language}) is {len(value)} chars: {value!r}")
        texts[language] = value
    if (x, y, z) in breakable:
        raise SystemExit(f"Dummy {key} stands on a breakable cell: {(x, y, z)}")
    if any(entry["at"] == [x, y, z] for entry in blocks):
        raise SystemExit(f"Dummy {key} shares its cell with a block: {(x, y, z)}")
    dummies.append(
        {"at": [x, y, z], "skin": skin, "animation": animation, "texts": texts}
    )


# ---------------------------------------------------------------------------
# Doors, seals and rooms.

def door_box(a, b):
    """The barrier cells of the door between the neighbouring rooms `a` and `b`."""
    ac, ar = a
    bc, br = b
    ax, az = X(ac), Z(ar)
    if bc == ac + 1:
        return make_box(ax + 24, 65, az + 11, ax + 25, 67, az + 12)
    if bc == ac - 1:
        return make_box(ax - 2, 65, az + 11, ax - 1, 67, az + 12)
    if br == ar + 1:
        return make_box(ax + 11, 65, az + 24, ax + 12, 67, az + 25)
    if br == ar - 1:
        return make_box(ax + 11, 65, az - 2, ax + 12, 67, az - 1)
    raise SystemExit(f"Rooms {a} and {b} are not neighbours")


def seal_above(box_, along_column, along=0):
    """A wall-top cell of the door box, `along` cells from its corner along the wall.

    `along_column` is true when the door joins two rooms of the same row: the wall then runs
    north to south (along z), and the seal steps along z. Otherwise the wall runs east to
    west (along x), and the seal steps along x.
    """
    (ax, _, az), _ = box_
    if along_column:
        return (ax, 68, az + along)
    return (ax + along, 68, az)


def wall_runs_along_z(a, b):
    return a[1] == b[1]


DOOR_BOX = [door_box(PATH[k], PATH[k + 1]) for k in range(24)]
EXIT_SEALS = [
    seal_above(DOOR_BOX[k], wall_runs_along_z(PATH[k], PATH[k + 1])) for k in range(24)
]
ENTRY_SEALS = [None] + [
    seal_above(
        DOOR_BOX[k - 1],
        wall_runs_along_z(PATH[k - 1], PATH[k]),
        along=6,
    )
    for k in range(1, 25)
]
# Stage 1 is the room of the spawn: its seal sits on the top of its north wall.
ENTRY_SEALS[0] = (X(2) + 6, 68, Z(2) - 1)
OUTER_EXIT = make_box(63, 65, -28, 64, 67, -27)


class Room:
    def __init__(self, index):
        self.index = index
        self.stage = index + 1
        self.c, self.r = PATH[index]
        self.X = X(self.c)
        self.Z = Z(self.r)
        self.area = make_box(self.X, 65, self.Z, self.X + 23, 67, self.Z + 23)
        self.entry_seal = ENTRY_SEALS[index]
        self.exit_door = DOOR_BOX[index] if index < 24 else None
        self.exit_seal = EXIT_SEALS[index] if index < 24 else None

    def at(self, lx, y, lz):
        return (self.X + lx, y, self.Z + lz)

    def put(self, lx, lz, name, y=65):
        block(self.X + lx, y, self.Z + lz, name)

    def paint(self, x1, z1, x2, z2, name):
        for x in range(min(x1, x2), max(x1, x2) + 1):
            for z in range(min(z1, z2), max(z1, z2) + 1):
                block(self.X + x, 64, self.Z + z, name)

    def support(self, x1, z1, x2=None, z2=None):
        x2 = x1 if x2 is None else x2
        z2 = z1 if z2 is None else z2
        for x in range(min(x1, x2), max(x1, x2) + 1):
            for z in range(min(z1, z2), max(z1, z2) + 1):
                placeable.add((self.X + x, 64, self.Z + z))

    def tray(self, x1, z1, x2=None, z2=None, floor="green_wool"):
        x2 = x1 if x2 is None else x2
        z2 = z1 if z2 is None else z2
        self.paint(x1, z1, x2, z2, floor)
        self.support(x1, z1, x2, z2)

    def supply(self, lx, lz, name):
        self.put(lx, lz, name)
        breakable.add(self.at(lx, 65, lz))
        placeable.add(self.at(lx, 64, lz))

    def supply_row(self, x1, z, names):
        for i, name in enumerate(names):
            self.supply(x1 + i, z, name)

    def cells(self, x1, z1, x2, z2):
        return make_box(
            self.X + min(x1, x2), 65, self.Z + min(z1, z2),
            self.X + max(x1, x2), 65, self.Z + max(z1, z2),
        )

    def inner(self, x1, z1, x2, z2, y1=65, y2=67):
        return make_box(
            self.X + min(x1, x2), y1, self.Z + min(z1, z2),
            self.X + max(x1, x2), y2, self.Z + max(z1, z2),
        )

    def dummy(self, lx, lz, skin, animation, key):
        add_dummy(self.X + lx, 65, self.Z + lz, skin, animation, key)

    def prepare(self):
        block(*self.entry_seal, "diamond_block")
        if self.index < 23:
            block(*self.exit_seal, "gold_block")


def add_entry_rule(room, title_key, body_key, extra_actions=()):
    state = room.stage
    condition = f"{inside(room.area)} and {is_at(room.entry_seal, 'diamond_block')}"
    actions = [big(title_key, body_key), put_air(room.entry_seal), *extra_actions]
    add_rule(f"sets-city-stage-{state}-brief", f"Stage {state}: brief", condition, actions)


def add_complete_rule(room, terms, title_key, body_key, extra_actions=()):
    state = room.stage
    condition = " and ".join(
        [inside(room.area)] + list(terms) + [is_at(room.exit_seal, "gold_block")]
    )
    actions = [
        destroy(room.exit_door),
        put_air(room.exit_seal),
        *extra_actions,
        big(title_key, body_key, "btn_continue"),
    ]
    add_rule(f"sets-city-stage-{state}-done", f"Stage {state}: complete", condition, actions)


def add_small_rule(rule_id, room, terms, key, seconds=6):
    condition = " and ".join([inside(room.area)] + list(terms))
    add_rule(rule_id, rule_id.replace("-", " "), condition, [small(key, seconds)])


def add_big_rule(rule_id, room, terms, title_key, body_key):
    condition = " and ".join([inside(room.area)] + list(terms))
    add_rule(rule_id, rule_id.replace("-", " "), condition, [big(title_key, body_key)])


def add_choose_rule(room, step, title_key, body_key, choices, allowed, after_key):
    condition = (
        f"{is_at(step, 'diamond_block')} and {inside(room.area)} and "
        f"panel.choose_block({{title: {rasa_texts(title_key)}, body: {rasa_texts(body_key)}, "
        f"choices: {json.dumps(choices)}}}, {json.dumps(allowed)})"
    )
    actions = ["player.give(player.chosen(), 1)", put_air(step), small(after_key, 6)]
    add_rule(
        f"sets-city-stage-{room.stage}-choose",
        f"Stage {room.stage}: choose a block",
        condition,
        actions,
    )


# ---------------------------------------------------------------------------
# Terrain, city ground and the academy.

def tree_blocks(x, z, ground=65):
    for y in range(ground, ground + 3):
        block(x, y, z, "oak_log")
    for dx in (-1, 0, 1):
        for dz in (-1, 0, 1):
            if dx or dz:
                block(x + dx, ground + 2, z + dz, "oak_leaves")
    for dx in (-1, 0, 1):
        for dz in (-1, 0, 1):
            block(x + dx, ground + 3, z + dz, "oak_leaves")


def lamp(x, z):
    block(x, 65, z, "oak_log")
    block(x, 66, z, "oak_log")
    block(x, 67, z, "lantern")


def stall(cx, cz, wool):
    for dx, dz in ((-1, -1), (1, -1), (-1, 1), (1, 1)):
        block(cx + dx, 65, cz + dz, "oak_log")
        block(cx + dx, 66, cz + dz, "oak_log")
    for dx in (-1, 0, 1):
        block(cx + dx, 65, cz + 1, "oak_planks")
    box(cx - 1, 67, cz - 1, cx + 1, 67, cz + 1, wool)
    block(cx, 68, cz, "lantern")


def building(x1, z1, x2, z2, wall, roof, side, door_cells, floor="cobblestone"):
    box(x1, 64, z1, x2, 64, z2, floor)
    box(x1, 65, z1, x2, 67, z2, wall)
    box(x1 + 1, 65, z1 + 1, x2 - 1, 67, z2 - 1, "air")
    d1, d2 = min(door_cells), max(door_cells)
    if side == "east":
        box(x2, 65, d1, x2, 66, d2, "air")
    elif side == "west":
        box(x1, 65, d1, x1, 66, d2, "air")
    elif side == "south":
        box(d1, 65, z2, d2, 66, z2, "air")
    elif side == "north":
        box(d1, 65, z1, d2, 66, z1, "air")
    box(x1, 68, z1, x2, 68, z2, roof)
    for cx, cz in ((x1, z1), (x1, z2), (x2, z1), (x2, z2)):
        for y in (65, 66, 67):
            block(cx, y, cz, "oak_log")
    block(x1 + 1, 65, z1 + 1, "lantern")


OUTER_AVOID = []


def in_rect(x, z, rect, margin=0):
    x1, z1, x2, z2 = rect
    return x1 - margin <= x <= x2 + margin and z1 - margin <= z <= z2 + margin


def build_terrain():
    for x0 in range(-TERRAIN, TERRAIN, 128):
        for z0 in range(-TERRAIN, TERRAIN, 128):
            box(x0, 64, z0, x0 + 127, 64, z0 + 127, "grass")
    # ponds (blue wool water with a sand shore)
    for (x1, z1, x2, z2) in (
        (203, 83, 237, 117),
        (-247, -137, -213, -103),
        (303, -297, 327, -273),
    ):
        box(x1, 64, z1, x2, 64, z2, "sand")
        box(x1 + 3, 64, z1 + 3, x2 - 3, 64, z2 - 3, "blue_wool")
    # hills
    for (x1, z1, x2, z2) in (
        (-320, -280, -240, -200),
        (250, 180, 330, 260),
        (-80, -430, 40, -350),
        (240, -380, 320, -300),
        (-420, 240, -340, 320),
        (-40, 300, 40, 380),
    ):
        box(x1, 65, z1, x2, 65, z2, "grass")
        box(x1 + 14, 66, z1 + 14, x2 - 14, 66, z2 - 14, "grass")
        box(x1 + 28, 67, z1 + 28, x2 - 28, 67, z2 - 28, "grass")
    # rock outcrops
    for (x1, z1, x2, z2, name) in (
        (160, -250, 180, -230, "stone"),
        (165, -245, 175, -235, "stone"),
        (-180, 180, -160, 200, "stone"),
        (360, 60, 380, 80, "hewn_stone"),
        (-360, -60, -340, -40, "stone"),
        (-200, -420, -170, -390, "hewn_stone"),
    ):
        for y in range(65, 66 + (1 if name == "hewn_stone" else 0)):
            box(x1, y, z1, x2, y, z2, name)
    OUTER_AVOID.extend(
        [
            (198, 78, 242, 122),
            (-252, -142, -208, -98),
            (298, -302, 332, -268),
            (-324, -284, -236, -196),
            (246, 176, 334, 264),
            (-84, -434, 44, -346),
            (236, -384, 324, -296),
            (-424, 236, -336, 324),
            (-44, 296, 44, 384),
            (156, -254, 184, -226),
            (-184, 176, -156, 204),
            (356, 56, 384, 84),
            (-364, -64, -336, -36),
            (-204, -424, -166, -386),
        ]
    )


def build_outer_forest():
    step = 44
    for gx in range(-TERRAIN + 12, TERRAIN - 12, step):
        for gz in range(-TERRAIN + 12, TERRAIN - 12, step):
            h = ((gx * 73856093) ^ (gz * 19349663)) & 0xFFFFFFFF
            h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
            h ^= h >> 16
            if h % 5 >= 2:
                continue
            x = gx + 6 + h % 21
            z = gz + 6 + (h >> 5) % 21
            if abs(x) < 172 and abs(z) < 172:
                continue
            if not (-TERRAIN + 6 <= x <= TERRAIN - 7 and -TERRAIN + 6 <= z <= TERRAIN - 7):
                continue
            if any(in_rect(x, z, rect, 5) for rect in OUTER_AVOID):
                continue
            tree_blocks(x, z)


def build_city_ground():
    # ring road around the academy
    box(-79, 64, -79, 78, 64, -68, "cobblestone")
    box(-79, 64, 65, 78, 64, 76, "cobblestone")
    box(-79, 64, -67, -68, 64, 64, "cobblestone")
    box(65, 64, -67, 76, 64, 64, "cobblestone")
    # avenue from the east gate of the academy to the plaza
    box(65, 64, -31, 96, 64, -24, "cobblestone")
    # plaza
    box(77, 64, -40, 117, 64, -8, "stone")
    # fountain: a cobblestone rim, blue water and a lantern pillar
    box(92, 65, -27, 102, 65, -21, "cobblestone")
    box(94, 65, -25, 100, 65, -23, "blue_wool")
    box(95, 65, -24, 99, 65, -24, "blue_wool")
    block(97, 65, -24, "hewn_stone")
    block(97, 66, -24, "hewn_stone")
    block(97, 67, -24, "lantern")
    # roads from the gates to the ring road
    box(-2, 64, -149, 1, 64, -80, "cobblestone")
    box(-2, 64, 77, 1, 64, 149, "cobblestone")
    box(79, 64, -2, 149, 64, 1, "cobblestone")
    box(-149, 64, -2, -80, 64, 1, "cobblestone")


def build_academy():
    # base floor
    box(-67, 64, -67, -2, 64, -2, "hewn_stone")
    box(-1, 64, -67, 64, 64, -2, "hewn_stone")
    box(-67, 64, -1, -2, 64, 64, "hewn_stone")
    box(-1, 64, -1, 64, 64, 64, "hewn_stone")
    # interior floor of every room
    for index in range(25):
        c, r = PATH[index]
        box(X(c), 64, Z(r), X(c) + 23, 64, Z(r) + 23, "limestone")
    # walls: shared lines and the outer north and west walls
    for c in range(5):
        x = X(c) + 24
        for z0, z1 in ((-67, 0), (1, 64)):
            box(x, 65, z0, x + 1, 67, z1, "brick_wall")
    for r in range(5):
        z = Z(r) + 24
        for x0, x1 in ((-67, 0), (1, 64)):
            box(x0, 65, z, x1, 67, z + 1, "brick_wall")
    for z0, z1 in ((-67, 0), (1, 64)):
        box(-67, 65, z0, -66, 67, z1, "brick_wall")
    for x0, x1 in ((-67, 0), (1, 64)):
        box(x0, 65, -67, x1, 67, -66, "brick_wall")
    # every door starts closed with barrier blocks
    for door in DOOR_BOX:
        (ax, ay, az), (bx, by, bz) = door
        box(ax, ay, az, bx, by, bz, "barrier")
    box(63, 65, -28, 64, 67, -27, "barrier")
    # lanterns on the top of the outer walls and corners
    for x, z in (
        (-66, -66), (64, -66), (-66, 64), (64, 64),
        (-50, -66), (0, -66), (50, -66),
        (-50, 64), (0, 64), (50, 64),
        (-66, -50), (-66, 0), (-66, 50),
        (64, -50), (64, 0), (64, 50),
    ):
        block(x, 68, z, "lantern")
    # a lantern in the corner of each room
    for index in range(25):
        c, r = PATH[index]
        block(X(c) + 1, 65, Z(r) + 1, "lantern")


def build_houses():
    houses = [
        (-140, -140, -129, -130, "brick_wall", "oak_planks", "east", (-135, -134)),
        (-116, -140, -105, -130, "cobblestone", "oak_planks", "south", (-111, -110)),
        (-140, -116, -129, -106, "limestone", "oak_planks", "east", (-111, -110)),
        (96, -140, 107, -130, "brick_wall", "oak_planks", "west", (-135, -134)),
        (122, -140, 133, -130, "cobblestone", "hewn_stone", "south", (127, 128)),
        (96, -116, 107, -106, "brick_wall", "oak_planks", "west", (-111, -110)),
        (96, 106, 107, 116, "limestone", "oak_planks", "north", (101, 102)),
        (122, 106, 133, 116, "brick_wall", "oak_planks", "west", (111, 112)),
        (96, 122, 107, 132, "cobblestone", "hewn_stone", "north", (101, 102)),
        (-140, 106, -129, 116, "brick_wall", "oak_planks", "east", (111, 112)),
        (-116, 106, -105, 116, "limestone", "oak_planks", "north", (-111, -110)),
        (-140, 122, -129, 132, "cobblestone", "hewn_stone", "east", (127, 128)),
    ]
    for x1, z1, x2, z2, wall, roof, side, cells in houses:
        building(x1, z1, x2, z2, wall, roof, side, cells)


def wall_segments(x1, z1, x2, z2):
    x = x1
    while x <= x2:
        end = min(x2, x + 127)
        box(x, 65, z1, end, 68, z2, "cobblestone")
        x = end + 1


def build_city_walls():
    w = CITY_WALL
    wall_segments(-w, -w - 1, w, -w)  # north wall, 2 thick
    wall_segments(-w, w, w, w + 1)  # south wall
    for z0, z1 in ((-w, 0), (1, w)):
        box(-w - 1, 65, z0, -w, 68, z1, "cobblestone")
        box(w, 65, z0, w + 1, 68, z1, "cobblestone")
    # corner towers with lanterns
    for cx, cz in ((-w, -w), (w, -w), (-w, w), (w, w)):
        for y in range(65, 72):
            block(cx, y, cz, "oak_log")
        block(cx, 72, cz, "lantern")
    # the four gates are closed with invisible barrier blocks
    box(-2, 65, -w - 1, 1, 68, -w, "barrier")
    box(-2, 65, w, 1, 68, w + 1, "barrier")
    box(w, 65, -2, w + 1, 68, 1, "barrier")
    box(-w - 1, 65, -2, -w, 68, 1, "barrier")


def build_city_decor():
    for cx, cz, wool in (
        (84, -15, "red_wool"),
        (110, -15, "yellow_wool"),
        (84, -33, "purple_wool"),
        (110, -33, "blue_wool"),
    ):
        stall(cx, cz, wool)
    for x, z in (
        (-88, -100), (-84, -70), (-88, -45), (-84, -20), (-88, 20), (-84, 45), (-88, 70),
        (-84, 100), (86, -110), (86, -90), (84, -58), (120, -58), (138, -62), (142, -10),
        (142, 40), (142, 70), (130, 86), (110, 86), (86, 86), (120, 92), (-60, -88),
        (-30, -88), (0, -88), (30, -88), (60, -88), (-60, 88), (-30, 88), (0, 88), (30, 88),
        (60, 88),
    ):
        tree_blocks(x, z)
    for x, z in (
        (80, -34), (80, -14), (114, -34), (114, -14), (90, -38), (104, -38), (90, -10),
        (104, -10), (5, -146), (-5, 146), (146, 5), (-146, -5), (-70, 80), (80, 70),
        (82, -42), (-82, -10), (0, -84), (0, 84),
    ):
        lamp(x, z)
    add_dummy(82, 65, -20, "Guard", "wave", "city_welcome")
    add_dummy(112, 65, -25, "Scholar", "point", "city_sign")
    # a review dummy by the west ring road
    add_dummy(-84, 65, 8, "Scholar", "point", "city_sign")


# ---------------------------------------------------------------------------
# The 23 stages.

def stage_1(room):
    room.dummy(17, 3, "Scholar", "point", "s1_dummy")
    room.supply_row(5, 6, ["oak_planks", "oak_log", "cobblestone", "sand"])
    tray = room.cells(14, 10, 15, 10)
    room.tray(14, 10, 15, 10)
    add_entry_rule(room, "s1_title", "s1_brief")
    add_small_rule(
        "sets-city-stage-1-wrong", room,
        [f"{count(tray, 'any')} > 0", f"({count(tray, 'cobblestone')} > 0 or {count(tray, 'sand')} > 0)"],
        "s1_wrong",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'oak_planks')} == 1", f"{count(tray, 'oak_log')} == 1", f"{count(tray, 'any')} == 2"],
        "s1_done_title", "s1_done",
    )


def stage_2(room):
    room.dummy(17, 3, "Miner", "wave", "s2_dummy")
    room.supply_row(5, 6, ["oak_planks", "cobblestone", "sand"])
    tray = room.cells(13, 10, 15, 10)
    room.tray(13, 10, 15, 10)
    add_entry_rule(room, "s2_title", "s2_brief")
    add_complete_rule(
        room,
        [
            f"{count(tray, 'oak_planks')} == 1",
            f"{count(tray, 'cobblestone')} == 1",
            f"{count(tray, 'sand')} == 1",
            f"{count(tray, 'any')} == 3",
        ],
        "s2_done_title", "s2_done",
    )


def stage_3(room):
    room.dummy(17, 3, "Courier", "point", "s3_dummy")
    room.supply_row(5, 6, ["oak_planks", "cobblestone", "hewn_stone"])
    green = room.cells(12, 8, 14, 8)
    blue = room.cells(12, 12, 14, 12)
    room.tray(12, 8, 14, 8, "green_wool")
    room.tray(12, 12, 14, 12, "blue_wool")
    flag = room.at(24, 68, 6)
    add_entry_rule(room, "s3_title", "s3_brief")
    add_rule(
        "sets-city-stage-3-order",
        "Stage 3: hint when the green row is full",
        f"{inside(room.area)} and {count(green, 'any')} == 3 and {count(blue, 'any')} == 0 "
        f"and {is_at(flag, 'air')}",
        [small("s3_mid", 8), put_at(flag, "diamond_block")],
    )
    condition = " and ".join(
        [
            inside(room.area),
            f"{count(blue, 'oak_planks')} == 1",
            f"{count(blue, 'cobblestone')} == 1",
            f"{count(blue, 'hewn_stone')} == 1",
            f"{count(blue, 'any')} == 3",
            f"{count(green, 'any')} == 0",
            is_at(flag, "diamond_block"),
            is_at(room.exit_seal, "gold_block"),
        ]
    )
    add_rule(
        "sets-city-stage-3-done",
        "Stage 3: the same set in the blue row",
        condition,
        [
            destroy(room.exit_door),
            put_air(room.exit_seal),
            put_air(flag),
            big("s3_done_title", "s3_done", "btn_continue"),
        ],
    )


def stage_4(room):
    room.dummy(17, 3, "Smith", "point", "s4_dummy")
    room.supply_row(5, 6, ["oak_planks", "oak_planks", "oak_planks", "cobblestone"])
    tray = room.cells(14, 10, 16, 10)
    room.tray(14, 10, 16, 10)
    add_entry_rule(room, "s4_title", "s4_brief")
    add_big_rule(
        "sets-city-stage-4-duplicate", room,
        [f"({count(tray, 'oak_planks')} > 1 or {count(tray, 'cobblestone')} > 1)"],
        "s4_dup_title", "s4_dup",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'oak_planks')} == 1", f"{count(tray, 'cobblestone')} == 1", f"{count(tray, 'any')} == 2"],
        "s4_done_title", "s4_done",
    )


def stage_5(room):
    room.dummy(17, 3, "Courier", "wave", "s5_dummy")
    red = room.cells(11, 7, 13, 7)
    room.paint(11, 7, 13, 7, "red_wool")
    room.support(11, 7, 13, 7)
    for i, name in enumerate(["oak_planks", "cobblestone", "hewn_stone"]):
        room.put(11 + i, 7, name)
        breakable.add(room.at(11 + i, 65, 7))
    green = room.cells(11, 12, 13, 12)
    room.tray(11, 12, 13, 12)
    add_entry_rule(room, "s5_title", "s5_brief")
    add_complete_rule(
        room,
        [
            f"{count(red, 'any')} == 0",
            f"{count(green, 'oak_planks')} == 1",
            f"{count(green, 'cobblestone')} == 1",
            f"{count(green, 'hewn_stone')} == 1",
            f"{count(green, 'any')} == 3",
        ],
        "s5_done_title", "s5_done",
    )


def stage_6(room):
    room.dummy(17, 3, "Miner", "point", "s6_dummy")
    room.supply_row(5, 6, ["cobblestone", "cobblestone", "hewn_stone", "oak_planks", "sand"])
    tray = room.cells(13, 10, 15, 10)
    room.tray(13, 10, 15, 10)
    add_entry_rule(room, "s6_title", "s6_brief")
    add_small_rule(
        "sets-city-stage-6-wrong", room,
        [f"({count(tray, 'oak_planks')} > 0 or {count(tray, 'sand')} > 0)"], "s6_wrong",
    )
    add_small_rule(
        "sets-city-stage-6-duplicate", room,
        [f"({count(tray, 'cobblestone')} > 1 or {count(tray, 'hewn_stone')} > 1)"], "s6_dup",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'cobblestone')} == 1", f"{count(tray, 'hewn_stone')} == 1", f"{count(tray, 'any')} == 2"],
        "s6_done_title", "s6_done",
    )


def stage_7(room):
    # The gate wall at local x = 8 splits the approach (east) from the warehouse (west).
    box(room.X + 8, 65, room.Z, room.X + 8, 67, room.Z + 23, "brick_wall")
    gate_box = room.inner(8, 11, 8, 12)
    (gx, gy, gz), (_, _, gz2) = gate_box
    box(gx, gy, gz, gx, 67, gz2, "barrier")
    gate_cell = (gx, 66, gz)
    approach = room.inner(9, 0, 23, 23)
    room.supply_row(15, 5, ["stone", "oak_planks", "oak_log"])
    tray = room.cells(3, 17, 4, 17)
    room.tray(3, 17, 4, 17)
    room.dummy(20, 3, "Guard", "point", "s7_dummy")
    # The gate refuses stone, the one block of the room outside R; blocks left over from
    # earlier missions do not close it.
    wrong = 'player.holds("stone")'
    carries = 'player.holds("oak_planks") and player.holds("oak_log")'
    add_entry_rule(room, "s7_title", "s7_brief")
    add_rule(
        "sets-city-stage-7-gate-open",
        "Stage 7: open the gate for carried members of R",
        f"{is_at(gate_cell, 'barrier')} and {inside(approach)} and {carries} and not {wrong}",
        [destroy(gate_box), small("s7_gate_open", 5)],
    )
    close_actions = [
        put_at((gx, y, z), "barrier") for y in (65, 66, 67) for z in (gz, gz2)
    ]
    add_rule(
        "sets-city-stage-7-gate-close",
        "Stage 7: close the gate when stone is carried or a member of R is missing",
        f"not {is_at(gate_cell, 'barrier')} and {inside(approach)} and ({wrong} or not ({carries}))",
        close_actions,
    )
    add_rule(
        "sets-city-stage-7-gate-wrong",
        "Stage 7: the gate explains stone, a block outside R",
        f"{inside(approach)} and {wrong}",
        [big("s7_gate_wrong_title", "s7_gate_wrong", "btn_got")],
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'oak_planks')} == 1", f"{count(tray, 'oak_log')} == 1", f"{count(tray, 'any')} == 2"],
        "s7_done_title", "s7_done",
    )


def stage_8(room):
    room.dummy(17, 3, "Scholar", "wave", "s8_dummy")
    step = room.at(6, 68, -1)
    block(*step, "diamond_block")
    tray = room.cells(11, 14, 11, 14)
    room.tray(11, 14, 11, 14)
    add_entry_rule(room, "s8_title", "s8_brief")
    add_choose_rule(
        room, step, "s8_choose_title", "s8_choose_body",
        ["oak_planks", "oak_log", "cobblestone", "sand"], ["oak_planks", "oak_log"], "s8_after",
    )
    add_complete_rule(
        room,
        [
            f"{count(tray, 'any')} == 1",
            f"({count(tray, 'oak_planks')} == 1 or {count(tray, 'oak_log')} == 1)",
        ],
        "s8_done_title", "s8_done",
    )


def stage_9(room):
    room.dummy(5, 9, "Scholar", "point", "s9_state_a")
    room.dummy(17, 9, "Scholar", "point", "s9_state_b")
    room.supply(11, 16, "gold_block")
    tray_a = room.cells(5, 13, 5, 13)
    tray_b = room.cells(17, 13, 17, 13)
    room.tray(5, 13, 5, 13)
    room.tray(17, 13, 17, 13)
    add_entry_rule(room, "s9_title", "s9_brief")
    add_small_rule("sets-city-stage-9-wrong", room, [f"{count(tray_b, 'any')} > 0"], "s9_wrong")
    add_complete_rule(
        room,
        [f"{count(tray_a, 'gold_block')} == 1", f"{count(tray_a, 'any')} == 1", f"{count(tray_b, 'any')} == 0"],
        "s9_done_title", "s9_done",
    )


def stage_10(room):
    room.dummy(17, 3, "Scholar", "wave", "s10_dummy")
    for i, name in enumerate(["oak_planks", "oak_log", "cobblestone", "hewn_stone"]):
        room.put(5 + i, 6, name)
    room.supply_row(5, 11, ["oak_planks", "oak_log", "cobblestone", "sand"])
    tray = room.cells(13, 12, 15, 12)
    room.tray(13, 12, 15, 12)
    room.supply(18, 16, "gold_block")
    button = room.cells(18, 16, 18, 16)
    add_entry_rule(room, "s10_title", "s10_brief")
    add_small_rule("sets-city-stage-10-wrong", room, [f"{count(tray, 'sand')} > 0"], "s10_wrong")
    add_complete_rule(
        room,
        [
            f"{count(tray, 'oak_planks')} == 1",
            f"{count(tray, 'oak_log')} == 1",
            f"{count(tray, 'cobblestone')} == 1",
            f"{count(tray, 'any')} == 3",
            f"{count(button, 'gold_block')} == 0",
        ],
        "s10_done_title", "s10_done",
    )


def stage_11(room):
    room.dummy(16, 3, "Smith", "wave", "s11_dummy")
    # the big house: a stone border on the floor and four oak log pillars
    for x in range(5, 19):
        room.paint(x, 6, x, 6, "stone")
        room.paint(x, 16, x, 16, "stone")
    for z in range(6, 17):
        room.paint(5, z, 5, z, "stone")
        room.paint(18, z, 18, z, "stone")
    for cx, cz in ((5, 6), (18, 6), (5, 16), (18, 16)):
        room.put(cx, cz, "oak_log", 65)
        room.put(cx, cz, "oak_log", 66)
    room.supply_row(6, 5, ["oak_planks", "oak_planks", "oak_planks", "oak_log", "oak_log"])
    target = room.cells(10, 9, 12, 10)
    room.paint(10, 9, 12, 9, "green_wool")
    room.support(10, 9, 12, 9)
    room.paint(10, 10, 10, 10, "green_wool")
    room.paint(12, 10, 12, 10, "green_wool")
    room.support(10, 10, 10, 10)
    room.support(12, 10, 12, 10)
    add_entry_rule(room, "s11_title", "s11_brief")
    add_complete_rule(
        room,
        [
            f"{count(target, 'oak_planks')} == 3",
            f"{count(target, 'oak_log')} == 2",
            f"{count(target, 'any')} == 5",
        ],
        "s11_done_title", "s11_done",
    )


def stage_12(room):
    room.dummy(5, 9, "Scholar", "point", "s12_state_a")
    room.dummy(17, 9, "Scholar", "point", "s12_state_b")
    for i, name in enumerate(["oak_planks", "oak_log", "cobblestone"]):
        room.put(7 + i, 6, name)
    room.supply(11, 16, "gold_block")
    tray_a = room.cells(5, 13, 5, 13)
    tray_b = room.cells(17, 13, 17, 13)
    room.tray(5, 13, 5, 13)
    room.tray(17, 13, 17, 13)
    add_entry_rule(room, "s12_title", "s12_brief")
    add_small_rule("sets-city-stage-12-wrong", room, [f"{count(tray_b, 'any')} > 0"], "s12_wrong")
    add_complete_rule(
        room,
        [f"{count(tray_a, 'gold_block')} == 1", f"{count(tray_a, 'any')} == 1", f"{count(tray_b, 'any')} == 0"],
        "s12_done_title", "s12_done",
    )


def stage_13(room):
    room.dummy(17, 3, "Scholar", "wave", "s13_dummy")
    for i, name in enumerate(["oak_planks", "oak_log", "cobblestone", "hewn_stone"]):
        room.put(6 + i, 6, name)
    room.supply_row(5, 10, ["oak_planks", "oak_log", "cobblestone", "hewn_stone", "sand"])
    tray = room.cells(12, 14, 14, 14)
    room.tray(12, 14, 14, 14)
    add_entry_rule(room, "s13_title", "s13_brief")
    add_small_rule("sets-city-stage-13-wrong", room, [f"{count(tray, 'sand')} > 0"], "s13_wrong")
    add_small_rule(
        "sets-city-stage-13-duplicate", room,
        [
            f"({count(tray, 'oak_planks')} > 1 or {count(tray, 'oak_log')} > 1 or "
            f"{count(tray, 'cobblestone')} > 1 or {count(tray, 'hewn_stone')} > 1)"
        ],
        "s13_dup",
    )
    add_complete_rule(
        room,
        [
            f"{count(tray, 'any')} == 2",
            f"({count(tray, 'oak_planks')} + {count(tray, 'oak_log')} + "
            f"{count(tray, 'cobblestone')} + {count(tray, 'hewn_stone')}) == 2",
            f"{count(tray, 'oak_planks')} <= 1",
            f"{count(tray, 'oak_log')} <= 1",
            f"{count(tray, 'cobblestone')} <= 1",
            f"{count(tray, 'hewn_stone')} <= 1",
        ],
        "s13_done_title", "s13_done",
    )


def stage_14(room):
    room.dummy(12, 3, "Scholar", "point", "s14_dummy")
    # two overlapping circles on the floor: A around (9, 12), B around (15, 12)
    for x in range(24):
        for z in range(24):
            in_a = (x - 9) ** 2 + (z - 12) ** 2 <= 4.4 ** 2
            in_b = (x - 15) ** 2 + (z - 12) ** 2 <= 4.4 ** 2
            if in_a and in_b:
                room.paint(x, z, x, z, "purple_wool")
            elif in_a:
                room.paint(x, z, x, z, "oak_planks")
            elif in_b:
                room.paint(x, z, x, z, "hewn_stone")
    pad_a = room.cells(5, 12, 5, 12)
    pad_b = room.cells(19, 12, 19, 12)
    overlap = room.cells(12, 11, 12, 12)
    room.support(5, 12, 5, 12)
    room.support(19, 12, 19, 12)
    room.support(12, 11, 12, 12)
    room.supply_row(8, 20, ["oak_planks", "hewn_stone", "cobblestone", "sand"])
    add_entry_rule(room, "s14_title", "s14_brief")
    add_small_rule(
        "sets-city-stage-14-wrong", room,
        [
            f"({count(pad_a, 'any')} > 0 and {count(pad_a, 'oak_planks')} == 0)",
            f"({count(pad_b, 'any')} > 0 and {count(pad_b, 'hewn_stone')} == 0)",
            f"({count(overlap, 'oak_planks')} > 0 or {count(overlap, 'hewn_stone')} > 0)",
            f"({count(pad_a, 'any')} > 1 or {count(pad_b, 'any')} > 1)",
        ],
        "s14_wrong",
    )
    add_complete_rule(
        room,
        [
            f"{count(pad_a, 'oak_planks')} == 1",
            f"{count(pad_a, 'any')} == 1",
            f"{count(pad_b, 'hewn_stone')} == 1",
            f"{count(pad_b, 'any')} == 1",
            f"{count(overlap, 'cobblestone')} == 1",
            f"{count(overlap, 'sand')} == 1",
            f"{count(overlap, 'any')} == 2",
        ],
        "s14_done_title", "s14_done",
    )


def stage_15(room):
    room.dummy(11, 3, "Scholar", "point", "s15_dummy")
    for i, name in enumerate(["oak_planks", "cobblestone", "hewn_stone", "sand"]):
        room.put(5 + i, 6, name)
    for i, name in enumerate(["cobblestone", "sand", "oak_log"]):
        room.put(13 + i, 6, name)
    step = room.at(6, 68, -1)
    block(*step, "diamond_block")
    tray = room.cells(11, 14, 11, 14)
    room.tray(11, 14, 11, 14, "purple_wool")
    add_entry_rule(room, "s15_title", "s15_brief")
    add_choose_rule(
        room, step, "s15_choose_title", "s15_choose_body",
        ["oak_planks", "oak_log", "cobblestone", "sand", "hewn_stone"],
        ["cobblestone", "sand"], "s15_after",
    )
    add_complete_rule(
        room,
        [
            f"{count(tray, 'any')} == 1",
            f"({count(tray, 'cobblestone')} == 1 or {count(tray, 'sand')} == 1)",
        ],
        "s15_done_title", "s15_done",
    )


def stage_16(room):
    room.dummy(11, 3, "Scholar", "wave", "s16_dummy")
    for i, name in enumerate(["oak_planks", "cobblestone", "hewn_stone", "sand"]):
        room.put(5 + i, 6, name)
    for i, name in enumerate(["cobblestone", "hewn_stone", "oak_log"]):
        room.put(13 + i, 6, name)
    room.supply_row(5, 20, ["oak_planks", "cobblestone", "hewn_stone", "sand", "oak_log"])
    tray = room.cells(11, 13, 12, 13)
    room.tray(11, 13, 12, 13, "purple_wool")
    add_entry_rule(room, "s16_title", "s16_brief")
    add_small_rule(
        "sets-city-stage-16-wrong", room,
        [
            f"({count(tray, 'oak_planks')} > 0 or {count(tray, 'sand')} > 0 or "
            f"{count(tray, 'oak_log')} > 0 or {count(tray, 'cobblestone')} > 1 or "
            f"{count(tray, 'hewn_stone')} > 1 or {count(tray, 'any')} > 2)"
        ],
        "s16_wrong",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'cobblestone')} == 1", f"{count(tray, 'hewn_stone')} == 1", f"{count(tray, 'any')} == 2"],
        "s16_done_title", "s16_done",
    )


def stage_17(room):
    room.dummy(12, 3, "Courier", "wave", "s17_dummy")
    warehouse_a = room.cells(4, 6, 6, 6)
    warehouse_b = room.cells(15, 6, 17, 6)
    room.supply_row(4, 6, ["oak_planks", "oak_log", "cobblestone"])
    room.supply_row(15, 6, ["oak_planks", "hewn_stone", "cobblestone"])
    center = room.cells(9, 12, 12, 12)
    room.tray(9, 12, 12, 12)
    duplicates = room.cells(10, 17, 11, 17)
    room.tray(10, 17, 11, 17, "yellow_wool")
    add_entry_rule(room, "s17_title", "s17_brief")
    add_big_rule(
        "sets-city-stage-17-duplicate", room,
        [
            f"({count(center, 'oak_planks')} > 1 or {count(center, 'oak_log')} > 1 or "
            f"{count(center, 'cobblestone')} > 1 or {count(center, 'hewn_stone')} > 1)"
        ],
        "s17_dup_title", "s17_dup",
    )
    add_complete_rule(
        room,
        [
            f"{count(warehouse_a, 'any')} == 0",
            f"{count(warehouse_b, 'any')} == 0",
            f"{count(center, 'oak_planks')} == 1",
            f"{count(center, 'oak_log')} == 1",
            f"{count(center, 'cobblestone')} == 1",
            f"{count(center, 'hewn_stone')} == 1",
            f"{count(center, 'any')} == 4",
            f"{count(duplicates, 'any')} == 2",
        ],
        "s17_done_title", "s17_done",
    )


def stage_18(room):
    room.dummy(12, 3, "Courier", "point", "s18_dummy")
    crate_a = room.cells(4, 6, 5, 6)
    crate_b = room.cells(10, 6, 11, 6)
    crate_c = room.cells(16, 6, 17, 6)
    room.supply_row(4, 6, ["oak_planks", "oak_log"])
    room.supply_row(10, 6, ["oak_log", "hewn_stone"])
    room.supply_row(16, 6, ["hewn_stone", "sand"])
    center = room.cells(9, 12, 12, 12)
    room.tray(9, 12, 12, 12)
    duplicates = room.cells(10, 17, 11, 17)
    room.tray(10, 17, 11, 17, "yellow_wool")
    add_entry_rule(room, "s18_title", "s18_brief")
    add_big_rule(
        "sets-city-stage-18-duplicate", room,
        [
            f"({count(center, 'oak_planks')} > 1 or {count(center, 'oak_log')} > 1 or "
            f"{count(center, 'hewn_stone')} > 1 or {count(center, 'sand')} > 1)"
        ],
        "s18_dup_title", "s18_dup",
    )
    add_complete_rule(
        room,
        [
            f"{count(crate_a, 'any')} == 0",
            f"{count(crate_b, 'any')} == 0",
            f"{count(crate_c, 'any')} == 0",
            f"{count(center, 'oak_planks')} == 1",
            f"{count(center, 'oak_log')} == 1",
            f"{count(center, 'hewn_stone')} == 1",
            f"{count(center, 'sand')} == 1",
            f"{count(center, 'any')} == 4",
            f"{count(duplicates, 'any')} == 2",
        ],
        "s18_done_title", "s18_done",
    )


def stage_19(room):
    room.dummy(11, 3, "Scholar", "wave", "s19_dummy")
    for i, name in enumerate(["oak_planks", "hewn_stone"]):
        room.put(5 + i, 6, name)
    for i, name in enumerate(["hewn_stone", "sand"]):
        room.put(12 + i, 6, name)
    room.put(15, 10, "hewn_stone")
    room.put(16, 10, "sand")
    step = room.at(6, 68, -1)
    block(*step, "diamond_block")
    tray = room.cells(11, 14, 11, 14)
    room.tray(11, 14, 11, 14)
    add_entry_rule(room, "s19_title", "s19_brief")
    add_choose_rule(
        room, step, "s19_choose_title", "s19_choose_body",
        ["oak_planks", "cobblestone", "oak_log", "sand"], ["oak_planks"], "s19_after",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'oak_planks')} == 1", f"{count(tray, 'any')} == 1"],
        "s19_done_title", "s19_done",
    )


def stage_20(room):
    room.dummy(12, 3, "Courier", "wave", "s20_dummy")
    crate_a = room.cells(4, 6, 5, 6)
    crate_b = room.cells(9, 6, 10, 6)
    crate_c = room.cells(14, 6, 15, 6)
    crate_d = room.cells(19, 6, 20, 6)
    room.supply_row(4, 6, ["oak_planks", "cobblestone"])
    room.supply_row(9, 6, ["cobblestone", "hewn_stone"])
    room.supply_row(14, 6, ["hewn_stone", "oak_log"])
    room.supply_row(19, 6, ["oak_log", "sand"])
    center = room.cells(9, 12, 13, 12)
    room.tray(9, 12, 13, 12)
    duplicates = room.cells(10, 17, 12, 17)
    room.tray(10, 17, 12, 17, "yellow_wool")
    add_entry_rule(room, "s20_title", "s20_brief")
    add_big_rule(
        "sets-city-stage-20-duplicate", room,
        [
            f"({count(center, 'oak_planks')} > 1 or {count(center, 'cobblestone')} > 1 or "
            f"{count(center, 'hewn_stone')} > 1 or {count(center, 'oak_log')} > 1 or "
            f"{count(center, 'sand')} > 1)"
        ],
        "s20_dup_title", "s20_dup",
    )
    add_complete_rule(
        room,
        [
            f"{count(crate_a, 'any')} == 0",
            f"{count(crate_b, 'any')} == 0",
            f"{count(crate_c, 'any')} == 0",
            f"{count(crate_d, 'any')} == 0",
            f"{count(center, 'oak_planks')} == 1",
            f"{count(center, 'cobblestone')} == 1",
            f"{count(center, 'hewn_stone')} == 1",
            f"{count(center, 'oak_log')} == 1",
            f"{count(center, 'sand')} == 1",
            f"{count(center, 'any')} == 5",
            f"{count(duplicates, 'any')} == 3",
        ],
        "s20_done_title", "s20_done",
    )


def stage_21(room):
    # Alex's farm and Emily's farm, the yellow answer area and its tray.
    room.paint(3, 6, 8, 9, "grass")
    for i, name in enumerate(["orange_wool", "red_wool", "purple_wool", "green_wool"]):
        room.put(4 + i, 7, name)
    room.paint(13, 6, 18, 9, "grass")
    for i, name in enumerate(["purple_wool", "green_wool", "yellow_wool"]):
        room.put(14 + i, 7, name)
    room.dummy(5, 11, "Gardener", "wave", "s21_alex")
    room.dummy(15, 11, "Gardener", "wave", "s21_emily")
    room.supply_row(4, 20, ["orange_wool", "red_wool", "purple_wool", "green_wool", "yellow_wool"])
    room.paint(13, 14, 22, 22, "yellow_wool")
    tray = room.cells(17, 17, 18, 17)
    room.support(17, 17, 18, 17)
    yellow_zone = room.inner(13, 14, 22, 22, 65, 67)
    yellow_seal = room.at(6, 68, -1)
    block(*yellow_seal, "diamond_block")
    add_entry_rule(room, "s21_title", "s21_brief")
    add_rule(
        "sets-city-stage-21-task",
        "Stage 21: the task in the yellow area",
        f"{is_at(yellow_seal, 'diamond_block')} and {inside(yellow_zone)}",
        [big("s21_task_title", "s21_task_body", "btn_got"), put_air(yellow_seal)],
    )
    add_small_rule(
        "sets-city-stage-21-wrong", room,
        [f"{count(tray, 'any')} > {count(tray, 'orange_wool')} + {count(tray, 'red_wool')}"],
        "s21_wrong",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'orange_wool')} == 1", f"{count(tray, 'red_wool')} == 1", f"{count(tray, 'any')} == 2"],
        "s21_done_title", "s21_done",
    )


def stage_22(room):
    room.dummy(11, 3, "Scholar", "wave", "s22_dummy")
    for i, name in enumerate(["oak_planks", "cobblestone", "hewn_stone", "sand"]):
        room.put(5 + i, 6, name)
    for i, name in enumerate(["cobblestone", "hewn_stone", "oak_log"]):
        room.put(13 + i, 6, name)
    room.supply_row(5, 20, ["oak_planks", "cobblestone", "hewn_stone", "sand", "oak_log"])
    tray = room.cells(11, 13, 12, 13)
    room.tray(11, 13, 12, 13)
    add_entry_rule(room, "s22_title", "s22_brief")
    add_small_rule(
        "sets-city-stage-22-wrong", room,
        [
            f"({count(tray, 'cobblestone')} > 0 or {count(tray, 'hewn_stone')} > 0 or "
            f"{count(tray, 'oak_log')} > 0 or {count(tray, 'oak_planks')} > 1 or "
            f"{count(tray, 'sand')} > 1 or {count(tray, 'any')} > 2)"
        ],
        "s22_wrong",
    )
    add_complete_rule(
        room,
        [f"{count(tray, 'oak_planks')} == 1", f"{count(tray, 'sand')} == 1", f"{count(tray, 'any')} == 2"],
        "s22_done_title", "s22_done",
    )


def stage_23(room):
    room.dummy(11, 3, "Scholar", "wave", "s23_dummy")
    for i, name in enumerate(["oak_planks", "cobblestone"]):
        room.put(5 + i, 6, name)
    for i, name in enumerate(["oak_planks", "cobblestone", "hewn_stone"]):
        room.put(12 + i, 6, name)
    room.supply_row(5, 10, ["oak_planks", "cobblestone"])
    tray = room.cells(11, 13, 12, 13)
    room.tray(11, 13, 12, 13)
    room.supply(18, 16, "gold_block")
    button = room.cells(18, 16, 18, 16)
    gold_cell = room.at(18, 65, 16)
    # A hidden flag on the wall top records that the tray was filled once: the gold block
    # answers only after the player tested the tray, and it comes back until then.
    flag = room.at(24, 68, 2)
    door_cell = (DOOR_BOX[22][0][0], 65, DOOR_BOX[22][0][2])
    add_entry_rule(room, "s23_title", "s23_brief")
    add_rule(
        "sets-city-stage-23-test",
        "Stage 23: note that the tray was filled to test the answer",
        f"{inside(room.area)} and {count(tray, 'any')} > 0 and {is_at(flag, 'air')} "
        f"and {is_at(door_cell, 'barrier')}",
        [put_at(flag, "diamond_block")],
    )
    add_small_rule("sets-city-stage-23-wrong", room, [f"{count(tray, 'any')} > 0"], "s23_wrong")
    add_rule(
        "sets-city-stage-23-guard",
        "Stage 23: the gold block waits for the tray test",
        f"{is_at(door_cell, 'barrier')} and {is_at(gold_cell, 'air')} and {is_at(flag, 'air')}",
        [
            put_at(gold_cell, "gold_block"),
            big("s23_need_test_title", "s23_need_test"),
        ],
    )
    add_complete_rule(
        room,
        [
            f"{count(tray, 'any')} == 0",
            f"{count(button, 'gold_block')} == 0",
            is_at(flag, "diamond_block"),
        ],
        "s23_done_title", "s23_done",
        extra_actions=[put_air(flag)],
    )


STAGES = [
    stage_1, stage_2, stage_3, stage_4, stage_5, stage_6, stage_7, stage_8, stage_9,
    stage_10, stage_11, stage_12, stage_13, stage_14, stage_15, stage_16, stage_17,
    stage_18, stage_19, stage_20, stage_21, stage_22, stage_23,
]


def build_academy_stages():
    for index, builder in enumerate(STAGES):
        room = Room(index)
        room.prepare()
        builder(room)


def build_graduation_and_gallery():
    grad = Room(23)
    block(*grad.entry_seal, "diamond_block")
    add_rule(
        "sets-city-graduation",
        "Graduation: open the gate to the city",
        f"{inside(grad.area)} and {is_at(grad.entry_seal, 'diamond_block')}",
        [
            destroy(OUTER_EXIT),
            destroy(grad.exit_door),
            put_air(grad.entry_seal),
            big("grad_title", "grad_body", "btn_continue"),
        ],
    )
    grad.dummy(13, 8, "Scholar", "cheer", "grad_dummy")
    # the gallery of sets, west of the graduation hall
    gallery = Room(24)
    gallery.dummy(12, 9, "Scholar", "wave", "gallery_dummy")
    for i, name in enumerate(
        ["oak_log", "oak_planks", "cobblestone", "hewn_stone", "sand", "purple_wool", "orange_wool"]
    ):
        gallery.put(8 + i, 6, name)
    gallery.put(6, 7, "lantern")
    gallery.put(18, 7, "lantern")


def build():
    build_terrain()
    build_city_ground()
    build_academy()
    build_houses()
    build_city_walls()
    build_academy_stages()
    build_graduation_and_gallery()
    build_city_decor()
    build_outer_forest()
    add_rule(
        "sets-city-pickaxe",
        "Give the wooden pickaxe back when it is missing",
        'player.count() > 0 and not player.holds("wooden_pickaxe")',
        ['player.give("wooden_pickaxe", 1)'],
    )
    if len(rules) > MAX_RULES:
        raise SystemExit(f"{len(rules)} rules: at most {MAX_RULES}")
    if len(breakable) > MAX_ACCESS or len(placeable) > MAX_ACCESS:
        raise SystemExit(
            f"access marks: {len(breakable)} breakable, {len(placeable)} placeable"
        )
    missing = [
        (key, language)
        for key in sorted(used_text_keys)
        for language in LANGUAGES
        if not text_of(key, language) or (language != "en" and not I18N.get(key, {}).get(language))
    ]
    if missing:
        raise SystemExit(f"Missing translations ({len(missing)}): {missing[:12]}")
    plan = {
        "name": "Sets City",
        "boxes": boxes,
        "blocks": blocks,
        "dummies": dummies,
        "breakable": [list(cell) for cell in sorted(breakable)],
        "placeable": [list(cell) for cell in sorted(placeable)],
        "rules": rules,
    }
    OUT.write_text(json.dumps(plan, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    longest = max(rules, key=lambda rule: len(rule["source"]))
    print(
        f"Wrote {OUT}\n"
        f"  boxes: {len(boxes)}, blocks: {len(blocks)}, dummies: {len(dummies)}\n"
        f"  breakable: {len(breakable)}, placeable: {len(placeable)}, rules: {len(rules)}\n"
        f"  longest rule: {longest['id']} ({len(longest['source'])} chars)"
    )


if __name__ == "__main__":
    build()
