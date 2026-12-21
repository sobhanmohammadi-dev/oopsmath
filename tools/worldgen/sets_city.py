#!/usr/bin/env python3
"""Builds the first map of the math game, Sets City, as assets/content/world.plan.json.

Run from the repository root:
    python3 tools/worldgen/sets_city.py
The game loads the plan as its default template and with --world-builder.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets/content/world.plan.json"

boxes = []
blocks = []
dummies = []
breakable = []
placeable = []


def box(x1, y1, z1, x2, y2, z2, block):
    boxes.append({"from": [x1, y1, z1], "to": [x2, y2, z2], "block": block})


def block(x, y, z, name):
    blocks.append({"at": [x, y, z], "block": name})


def cell_range(x1, x2, y1, y2, z1, z2):
    for x in range(min(x1, x2), max(x1, x2) + 1):
        for y in range(min(y1, y2), max(y1, y2) + 1):
            for z in range(min(z1, z2), max(z1, z2) + 1):
                yield x, y, z


def dummy(x, y, z, skin, animation, texts):
    dummies.append(
        {"at": [x, y, z], "skin": skin, "animation": animation, "texts": texts}
    )


def building(x1, z1, x2, z2, floor, wall, roof, wall_top, door):
    """A rectangular building, open in the middle of the side `door`: ('west'|'east'|'north'|'south', a, b)."""
    box(x1, 64, z1, x2, 64, z2, floor)
    side, a, b = door
    for x in range(x1, x2 + 1):
        for z in range(z1, z2 + 1):
            edge_x = x in (x1, x2)
            edge_z = z in (z1, z2)
            if not (edge_x or edge_z):
                continue
            if (edge_x and edge_z):
                pass
            for y in range(65, 65 + wall_top):
                in_door = False
                if y <= 66:
                    if side == "west" and x == x1 and z in (a, b):
                        in_door = True
                    if side == "east" and x == x2 and z in (a, b):
                        in_door = True
                    if side == "north" and z == z1 and x in (a, b):
                        in_door = True
                    if side == "south" and z == z2 and x in (a, b):
                        in_door = True
                if not in_door:
                    block(x, y, z, wall)
    box(x1, 65 + wall_top, z1, x2, 65 + wall_top, z2, roof)


# The ground, the plaza and the two roads of Sets City.
box(-26, 64, -26, 26, 64, 26, "grass")
box(-5, 64, -5, 5, 64, 5, "stone")
box(-1, 64, -26, 1, 64, 26, "cobblestone")
box(-26, 64, -1, 26, 64, 1, "stone")
# A low city wall around the platform so nobody walks off into the Void.
box(-26, 65, -26, 26, 66, -26, "cobblestone")
box(-26, 65, 26, 26, 66, 26, "cobblestone")
box(-26, 65, -25, -26, 66, 25, "cobblestone")
box(26, 65, -25, 26, 66, 25, "cobblestone")

# Storage depot (west): two rows of blocks to sort.
building(-17, -10, -10, -2, "cobblestone", "oak_log", "oak_planks", 4, ("east", -7, -6))
box(-16, 65, -8, -14, 65, -7, "oak_planks")
box(-16, 65, -5, -14, 65, -4, "stone")
for x, y, z in list(cell_range(-16, -14, 65, 65, -8, -7)) + list(
    cell_range(-16, -14, 65, 65, -5, -4)
):
    breakable.append([x, y, z])

# Garage A (east, north): the set of wood.
building(9, -12, 17, -4, "hewn_stone", "oak_log", "oak_planks", 4, ("west", -9, -8))
for x, y, z in cell_range(11, 13, 65, 65, -10, -9):
    breakable.append([x, y, z])
for x, y, z in cell_range(11, 13, 64, 64, -10, -9):
    placeable.append([x, y, z])

# Garage B (east, south): the set of stone.
building(9, 4, 17, 12, "hewn_stone", "cobblestone", "stone", 4, ("west", 7, 8))
for x, y, z in cell_range(11, 13, 65, 65, 8, 9):
    breakable.append([x, y, z])
for x, y, z in cell_range(11, 13, 64, 64, 8, 9):
    placeable.append([x, y, z])

# Four small houses around the city.
building(-25, -21, -20, -16, "cobblestone", "oak_log", "oak_planks", 3, ("east", -19, -18))
building(-25, 16, -20, 21, "cobblestone", "cobblestone", "oak_planks", 3, ("east", 18, 19))
building(20, -22, 25, -17, "cobblestone", "oak_log", "cobblestone", 3, ("west", -20, -19))
building(20, 17, 25, 22, "cobblestone", "stone", "oak_planks", 3, ("west", 19, 20))

# Lamps at the corners of the plaza: an oak log post with a lantern.
for x, z in [(-5, -5), (5, -5), (-5, 5), (5, 5)]:
    block(x, 65, z, "oak_log")
    block(x, 66, z, "oak_log")
    block(x, 67, z, "lantern")

# Dummies: the mayor, the mission giver, and the two garage signs.
dummy(
    -3,
    65,
    -4,
    "Scholar",
    "wave",
    {
        "en": "Welcome to Sets City! Sets collect things that share a property. Today: wood and stone.",
        "fr": "Bienvenue a Sets City ! Un ensemble reunit ce qui partage une propriete. Aujourd'hui : le bois et la pierre.",
        "pt": "Bem-vindo a Sets City! Um conjunto reune o que tem uma propriedade em comum. Hoje: madeira e pedra.",
    },
)
dummy(
    -9,
    65,
    -6,
    "Miner",
    "point",
    {
        "en": "Mission 1: break the 6 oak planks and 6 stone blocks here. Put the wood in Garage A and the stone in Garage B.",
        "fr": "Mission 1 : casse les 6 planches en chene et les 6 blocs de pierre ici. Mets le bois dans le Garage A et la pierre dans le Garage B.",
        "pt": "Missao 1: quebre as 6 tabuas de carvalho e os 6 blocos de pedra aqui. Ponha a madeira na Garagem A e a pedra na Garagem B.",
    },
)
dummy(
    8,
    65,
    -11,
    "Smith",
    "point",
    {
        "en": "Garage A: the set of WOOD. Put the oak planks on the green slots.",
        "fr": "Garage A : l'ensemble BOIS. Pose les planches en chene sur les emplacements verts.",
        "pt": "Garagem A: o conjunto MADEIRA. Coloque as tabuas de carvalho nos lugares verdes.",
    },
)
dummy(
    8,
    65,
    11,
    "Guard",
    "point",
    {
        "en": "Garage B: the set of STONE. Put the cobblestone on the green slots.",
        "fr": "Garage B : l'ensemble PIERRE. Pose les blocs de pierre sur les emplacements verts.",
        "pt": "Garagem B: o conjunto PEDRA. Coloque os blocos de pedra nos lugares verdes.",
    },
)

BRIEF_TITLE = {
    "en": "Sets City - Mission 1: Sorting the Storage",
    "fr": "Sets City - Mission 1 : Ranger le stock",
    "pt": "Sets City - Missao 1: Organizar o estoque",
}
BRIEF_BODY = {
    "en": "Storage holds two sets of blocks:\n- 6 oak planks (wood)\n- 6 stone blocks\n\nPut every wood block in Garage A and every stone block in Garage B.\n\nBreak a block in storage to pick it up. Then right-click the floor of a green slot in the right garage to place it. Wrong blocks can be broken again.\n\nA wooden pickaxe is in your inventory to mine the stone.",
    "fr": "Le stock contient deux ensembles de blocs :\n- 6 planches en chene (bois)\n- 6 blocs de pierre\n\nMets tout le bois dans le Garage A et toute la pierre dans le Garage B.\n\nCasse un bloc dans le stock pour le ramasser. Puis fais un clic droit sur le sol d'un emplacement vert du bon garage pour le poser. Un mauvais bloc peut etre casse a nouveau.\n\nUne pioche en bois est dans ton inventaire pour miner la pierre.",
    "pt": "O estoque tem dois conjuntos de blocos:\n- 6 tabuas de carvalho (madeira)\n- 6 blocos de pedra\n\nPonha toda a madeira na Garagem A e toda a pedra na Garagem B.\n\nQuebre um bloco no estoque para pega-lo. Depois clique com o botao direito no chao de um lugar verde da garagem certa para colocar. Blocos errados podem ser quebrados de novo.\n\nUma picareta de madeira esta no seu inventario para minerar a pedra.",
}
BRIEF_BUTTON = {"en": "Start", "fr": "Commencer", "pt": "Comecar"}
BRIEF_HINT = {
    "en": "Mission 1: wood in Garage A, stone in Garage B.",
    "fr": "Mission 1 : le bois dans le Garage A, la pierre dans le Garage B.",
    "pt": "Missao 1: madeira na Garagem A, pedra na Garagem B.",
}
DONE_TITLE = {
    "en": "Mission 1 complete!",
    "fr": "Mission 1 terminee !",
    "pt": "Missao 1 concluida!",
}
DONE_BODY = {
    "en": "Well done! Garage A holds the set of wood and Garage B holds the set of stone.\n\nA set is a collection of things that share a property. Here the property was the material: wood or stone.\n\nNext missions will ask more questions about sets.",
    "fr": "Bravo ! Le Garage A contient l'ensemble du bois et le Garage B l'ensemble de la pierre.\n\nUn ensemble regroupe des objets qui partagent une propriete. Ici, la propriete etait la matiere : bois ou pierre.\n\nLes prochaines missions poseront d'autres questions sur les ensembles.",
    "pt": "Muito bem! A Garagem A tem o conjunto da madeira e a Garagem B o conjunto da pedra.\n\nUm conjunto reune objetos que tem uma propriedade em comum. Aqui a propriedade era o material: madeira ou pedra.\n\nAs proximas missoes vao fazer mais perguntas sobre conjuntos.",
}
DONE_HINT = {
    "en": "Mission 1 complete: the sets are sorted!",
    "fr": "Mission 1 terminee : les ensembles sont tries !",
    "pt": "Missao 1 concluida: os conjuntos estao organizados!",
}
WRONG_HINT = {
    "en": "Not in the right set! Stone goes to Garage B, wood goes to Garage A. Break the wrong block to try again.",
    "fr": "Mauvais ensemble ! La pierre va au Garage B, le bois au Garage A. Casse le mauvais bloc pour reessayer.",
    "pt": "Conjunto errado! Pedra vai para a Garagem B, madeira para a Garagem A. Quebre o bloco errado para tentar de novo.",
}


def rasa_text(mapping):
    escaped = {}
    for key, value in mapping.items():
        escaped[key] = (
            value.replace("\\", "\\\\")
            .replace('"', '\\"')
            .replace("\n", "\\n")
        )
    return "{" + ", ".join(f'{key}: "{value}"' for key, value in escaped.items()) + "}"


rules = [
    {
        "id": "sets-city-mission-1-brief",
        "name": "Mission 1: Sorting the Storage",
        "source": (
            "if player.count() > 0: "
            f"panel.big({rasa_text(BRIEF_TITLE)}, {rasa_text(BRIEF_BODY)}, {rasa_text(BRIEF_BUTTON)}); "
            'player.give("wooden_pickaxe", 1); '
            f"panel.small({rasa_text(BRIEF_HINT)}, 10)"
        ),
        "enabled": True,
    },
    {
        "id": "sets-city-pickaxe",
        "name": "Mission 1: give back the wooden pickaxe",
        "source": (
            'if player.count() > 0 and not player.holds("wooden_pickaxe"): '
            'player.give("wooden_pickaxe", 1)'
        ),
        "enabled": True,
    },
    {
        "id": "sets-city-mission-1-wrong-set",
        "name": "Mission 1: warning for a block in the wrong garage",
        "source": (
            "if blocks.count(10, 65, -11, 16, 65, -5, \"cobblestone\") > 0 "
            "or blocks.count(10, 65, 5, 16, 65, 11, \"oak_planks\") > 0: "
            f"panel.small({rasa_text(WRONG_HINT)}, 6)"
        ),
        "enabled": True,
    },
    {
        "id": "sets-city-mission-1-complete",
        "name": "Mission 1: the sets are sorted",
        "source": (
            "if blocks.count(-16, 65, -8, -14, 65, -7, \"oak_planks\") == 0 "
            "and blocks.count(-16, 65, -5, -14, 65, -4, \"stone\") == 0 "
            "and blocks.count(10, 65, -11, 16, 65, -5, \"oak_planks\") == 6 "
            "and blocks.count(10, 65, -11, 16, 65, -5, \"cobblestone\") == 0 "
            "and blocks.count(10, 65, 5, 16, 65, 11, \"cobblestone\") == 6 "
            "and blocks.count(10, 65, 5, 16, 65, 11, \"oak_planks\") == 0: "
            f"panel.big({rasa_text(DONE_TITLE)}, {rasa_text(DONE_BODY)}, "
            f"{rasa_text({'en': 'Continue', 'fr': 'Continuer', 'pt': 'Continuar'})}); "
            f"panel.small({rasa_text(DONE_HINT)}, 8)"
        ),
        "enabled": True,
    },
]

plan = {
    "name": "Sets City",
    "boxes": boxes,
    "blocks": blocks,
    "dummies": dummies,
    "breakable": sorted(breakable),
    "placeable": sorted(placeable),
    "rules": rules,
}

OUT.write_text(json.dumps(plan, indent=2, ensure_ascii=False) + "\n")
print(f"Wrote {OUT} ({len(boxes)} boxes, {len(blocks)} blocks, {len(dummies)} dummies, {len(rules)} rules)")
