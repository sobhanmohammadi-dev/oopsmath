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
    """A rectangular building, open in the cells `door`: ('west'|'east'|'north'|'south', cells...)."""
    box(x1, 64, z1, x2, 64, z2, floor)
    side, *cells = door
    for x in range(x1, x2 + 1):
        for z in range(z1, z2 + 1):
            if x not in (x1, x2) and z not in (z1, z2):
                continue
            for y in range(65, 65 + wall_top):
                in_door = False
                if y <= 66:
                    if side == "west" and x == x1 and z in cells:
                        in_door = True
                    if side == "east" and x == x2 and z in cells:
                        in_door = True
                    if side == "north" and z == z1 and x in cells:
                        in_door = True
                    if side == "south" and z == z2 and x in cells:
                        in_door = True
                if not in_door:
                    block(x, y, z, wall)
    box(x1, 65 + wall_top, z1, x2, 65 + wall_top, z2, roof)


def tree(x, z):
    for y in (65, 66, 67):
        block(x, y, z, "oak_log")
    for dx in (-1, 0, 1):
        for dz in (-1, 0, 1):
            if dx or dz:
                block(x + dx, 67, z + dz, "oak_leaves")
    for dx in (-1, 0, 1):
        for dz in (-1, 0, 1):
            block(x + dx, 68, z + dz, "oak_leaves")


def stall(cx, cz):
    for dx, dz in [(-1, -1), (1, -1), (-1, 1), (1, 1)]:
        block(cx + dx, 65, cz + dz, "oak_log")
        block(cx + dx, 66, cz + dz, "oak_log")
    for dx in (-1, 0, 1):
        block(cx + dx, 65, cz + 1, "oak_planks")
    box(cx - 1, 67, cz - 1, cx + 1, 67, cz + 1, "oak_planks")
    block(cx, 68, cz, "lantern")


# ---------------------------------------------------------------------------
# Ground, roads, paths, plaza and the city wall.

box(-28, 64, -28, 28, 64, 28, "grass")
box(-2, 64, -27, 2, 64, 27, "cobblestone")
box(-27, 64, -1, 27, 64, 1, "stone")
box(-12, 64, -6, -2, 64, -4, "cobblestone")
box(3, 64, -11, 11, 64, -9, "cobblestone")
box(3, 64, 8, 11, 64, 10, "cobblestone")
box(-6, 64, -6, 6, 64, 6, "stone")

# City wall: three blocks high, with a log tower and a lantern at each corner.
box(-28, 65, -28, 28, 67, -28, "cobblestone")
box(-28, 65, 28, 28, 67, 28, "cobblestone")
box(-28, 65, -27, -28, 67, 27, "cobblestone")
box(28, 65, -27, 28, 67, 27, "cobblestone")
for cx, cz in [(-28, -28), (28, -28), (-28, 28), (28, 28)]:
    for y in range(65, 71):
        block(cx, y, cz, "oak_log")
    block(cx, 71, cz, "lantern")

# ---------------------------------------------------------------------------
# Buildings.

# Storage depot (west): 6 oak planks and 6 stone blocks to sort.
building(-22, -10, -12, -1, "hewn_stone", "oak_log", "oak_planks", 4, ("east", -6, -5, -4))
box(-20, 65, -8, -18, 65, -7, "oak_planks")
box(-20, 65, -4, -18, 65, -3, "stone")
box(-21, 65, -8, -21, 66, -8, "oak_planks")
box(-21, 65, -3, -21, 66, -3, "stone")
for x, y, z in list(cell_range(-20, -18, 65, 65, -8, -7)) + list(
    cell_range(-20, -18, 65, 65, -4, -3)
):
    breakable.append([x, y, z])

# Garage A (east, north): the set of wood.
building(11, -15, 22, -6, "hewn_stone", "oak_log", "oak_planks", 4, ("west", -11, -10, -9))
for x, y, z in cell_range(14, 16, 65, 65, -12, -11):
    breakable.append([x, y, z])
for x, y, z in cell_range(14, 16, 64, 64, -12, -11):
    placeable.append([x, y, z])

# Garage B (east, south): the set of stone.
building(11, 5, 22, 14, "hewn_stone", "cobblestone", "stone", 4, ("west", 8, 9, 10))
for x, y, z in cell_range(14, 16, 65, 65, 9, 10):
    breakable.append([x, y, z])
for x, y, z in cell_range(14, 16, 64, 64, 9, 10):
    placeable.append([x, y, z])

# Four small houses in the corners of the city.
building(-27, -27, -22, -22, "cobblestone", "oak_log", "oak_planks", 3, ("east", -25, -24))
building(-27, 18, -22, 23, "cobblestone", "cobblestone", "oak_planks", 3, ("east", 20, 21))
building(19, -27, 24, -22, "cobblestone", "oak_log", "cobblestone", 3, ("west", -25, -24))
building(19, 18, 24, 23, "cobblestone", "stone", "oak_planks", 3, ("west", 20, 21))

# ---------------------------------------------------------------------------
# Plaza: two overlapping square rings, a picture of two sets that intersect.
for x in range(-5, 2):
    for z in range(-3, 4):
        if x in (-5, 1) or z in (-3, 3):
            block(x, 64, z, "oak_planks")
for x in range(-1, 6):
    for z in range(-3, 4):
        if x in (-1, 5) or z in (-3, 3):
            in_wood = -5 <= x <= 1 and (-3 <= z <= 3) and (x in (-5, 1) or z in (-3, 3))
            block(x, 64, z, "hewn_stone" if in_wood else "cobblestone")

# Lamps at the corners of the plaza.
for x, z in [(-6, -6), (6, -6), (-6, 6), (6, 6)]:
    block(x, 65, z, "oak_log")
    block(x, 66, z, "oak_log")
    block(x, 67, z, "lantern")

# Market stalls around the plaza.
for cx, cz in [(-9, 3), (-9, -10), (7, 3), (7, -3)]:
    stall(cx, cz)

# Trees between the buildings.
for x, z in [(-9, -19), (-9, 19), (7, -21), (7, 21), (25, -8), (25, 8), (-24, 8), (-24, -8)]:
    tree(x, z)

# ---------------------------------------------------------------------------
# Dummies: the mayor, the teacher, the mission giver and the two garage signs.

dummy(
    -3,
    65,
    5,
    "Scholar",
    "wave",
    {
        "en": "Welcome to Sets City! A set is a group of things that share a property. Today we sort blocks by their material: wood or stone.",
        "fr": "Bienvenue a Sets City ! Un ensemble reunit des choses qui partagent une propriete. Aujourd'hui, on trie les blocs par matiere : bois ou pierre.",
        "pt": "Bem-vindo a Sets City! Um conjunto reune coisas que tem uma propriedade em comum. Hoje vamos separar blocos por material: madeira ou pedra.",
    },
)
dummy(
    4,
    65,
    -5,
    "Scholar",
    "point",
    {
        "en": "Look at the floor of the plaza. The wood ring and the stone ring are two sets. Where they cross, the blocks are in both sets at once.",
        "fr": "Regarde le sol de la place. L'anneau de bois et l'anneau de pierre sont deux ensembles. La ou ils se croisent, les blocs sont dans les deux ensembles.",
        "pt": "Olhe o chao da praca. O anel de madeira e o anel de pedra sao dois conjuntos. Onde eles se cruzam, os blocos estao nos dois conjuntos.",
    },
)
dummy(
    -10,
    65,
    -7,
    "Miner",
    "point",
    {
        "en": "Storage depot: break the 6 oak planks and the 6 stone blocks. Red-tinted blocks can be broken with your pickaxe.",
        "fr": "Depot : casse les 6 planches en chene et les 6 blocs de pierre. Les blocs teintes en rouge se cassent avec ta pioche.",
        "pt": "Deposito: quebre as 6 tabuas de carvalho e os 6 blocos de pedra. Blocos com tom vermelho podem ser quebrados com sua picareta.",
    },
)
dummy(
    10,
    65,
    -14,
    "Smith",
    "point",
    {
        "en": "Garage A holds the WOOD set. Put all 6 oak planks on the green floor cells.",
        "fr": "Le Garage A contient l'ensemble BOIS. Pose les 6 planches en chene sur les cases vertes du sol.",
        "pt": "A Garagem A guarda o conjunto MADEIRA. Coloque as 6 tabuas de carvalho nas casas verdes do chao.",
    },
)
dummy(
    10,
    65,
    15,
    "Guard",
    "point",
    {
        "en": "Garage B holds the STONE set. Put all 6 cobblestone blocks on the green floor cells.",
        "fr": "Le Garage B contient l'ensemble PIERRE. Pose les 6 blocs de pierre sur les cases vertes du sol.",
        "pt": "A Garagem B guarda o conjunto PEDRA. Coloque os 6 blocos de pedra nas casas verdes do chao.",
    },
)

# ---------------------------------------------------------------------------
# Mission texts.

BRIEF_TITLE = {
    "en": "Sets City - Mission 1: Sort the Two Sets",
    "fr": "Sets City - Mission 1 : Trier les deux ensembles",
    "pt": "Sets City - Missao 1: Separar os dois conjuntos",
    "fa": "شهر مجموعه‌ها - ماموریت ۱: دو مجموعه را مرتب کن",
    "ar": "مدينة المجموعات - المهمة 1: رتّب المجموعتين",
}
BRIEF_BODY = {
    "en": (
        "Welcome to Sets City! In this mission you sort blocks into two sets: WOOD and STONE.\n\n"
        "1. Go west from the plaza to the Storage depot. Break the 6 oak planks and the 6 stone blocks inside. "
        "Blocks with a red tint can be broken.\n"
        "2. Carry the 6 oak planks to Garage A, north-east of the plaza. Green floor cells show where you can place blocks. "
        "Put all 6 oak planks in Garage A.\n"
        "3. The stone blocks break into cobblestone. Carry the 6 cobblestone blocks to Garage B, south-east of the plaza, "
        "and put all 6 there.\n\n"
        "Each garage is a set. If a block belongs to the other set, break it and move it. "
        "Your wooden pickaxe is in your inventory. Follow the lamp posts and the signs to find the garages."
    ),
    "fr": (
        "Bienvenue a Sets City ! Dans cette mission, tu tries des blocs en deux ensembles : BOIS et PIERRE.\n\n"
        "1. Va a l'ouest de la place, au depot. Casse les 6 planches en chene et les 6 blocs de pierre a l'interieur. "
        "Les blocs teintes en rouge peuvent etre casses.\n"
        "2. Porte les 6 planches en chene au Garage A, au nord-est de la place. Les cases vertes du sol montrent ou poser un bloc. "
        "Pose les 6 planches en chene dans le Garage A.\n"
        "3. Les blocs de pierre donnent des blocs de pierre taillee. Porte les 6 au Garage B, au sud-est de la place, et pose-les tous.\n\n"
        "Chaque garage est un ensemble. Si un bloc appartient a l'autre ensemble, casse-le et deplace-le. "
        "Ta pioche en bois est dans ton inventaire. Suis les lampadaires et les panneaux pour trouver les garages."
    ),
    "pt": (
        "Bem-vindo a Sets City! Nesta missao voce separa blocos em dois conjuntos: MADEIRA e PEDRA.\n\n"
        "1. Va para oeste da praca ate o Deposito. Quebre as 6 tabuas de carvalho e os 6 blocos de pedra la dentro. "
        "Blocos com tom vermelho podem ser quebrados.\n"
        "2. Leve as 6 tabuas de carvalho para a Garagem A, a nordeste da praca. Casas verdes no chao mostram onde colocar blocos. "
        "Coloque as 6 tabuas de carvalho na Garagem A.\n"
        "3. Os blocos de pedra viram pedregulho. Leve os 6 blocos de pedregulho para a Garagem B, a sudeste da praca, e coloque todos la.\n\n"
        "Cada garagem e um conjunto. Se um bloco pertencer ao outro conjunto, quebre-o e mova-o. "
        "Sua picareta de madeira esta no inventario. Siga os postes de luz e as placas para achar as garagens."
    ),
    "fa": (
        "به شهر مجموعه‌ها خوش آمدی! در این ماموریت بلوک‌ها را در دو مجموعه مرتب می‌کنی: چوب و سنگ.\n\n"
        "۱. از میدان به سمت غرب برو تا انبار. داخل انبار ۶ تخته‌چوب بلوط و ۶ بلوک سنگ را بشکن. "
        "بلوک‌هایی که ته‌رنگ قرمز دارند را می‌توانی بشکنی.\n"
        "۲. ۶ تخته‌چوب بلوط را به گاراژ A، در شمال شرقی میدان، ببر. خانه‌های سبز روی زمین نشان می‌دهند کجا می‌توانی بلوک بگذاری. "
        "هر ۶ تخته‌چوب را در گاراژ A بگذار.\n"
        "۳. بلوک‌های سنگ به سنگ‌فرش تبدیل می‌شوند. ۶ سنگ‌فرش را به گاراژ B، در جنوب شرقی میدان، ببر و هر ۶ را آنجا بگذار.\n\n"
        "هر گاراژ یک مجموعه است. اگر بلوکی به مجموعهٔ دیگر تعلق دارد، آن را بشکن و جابه‌جا کن. "
        "کلنگ چوبی در کیفت است. برای پیدا کردن گاراژها چراغ‌ها و تابلوها را دنبال کن."
    ),
    "ar": (
        "مرحبًا بك في مدينة المجموعات! في هذه المهمة ترتّب البلوكات في مجموعتين: الخشب والحجر.\n\n"
        "1. اذهب غربًا من الساحة إلى المستودع. اكسر 6 ألواح خشب البلوط و6 بلوكات حجر في الداخل. "
        "البلوكات التي لونها أحمر يمكن كسرها.\n"
        "2. احمل 6 ألواح خشب البلوط إلى المرآب A شمال شرق الساحة. الخانات الخضراء على الأرض تُظهر أين يمكنك وضع البلوكات. "
        "ضع كل ألواح الخشب الستة في المرآب A.\n"
        "3. بلوكات الحجر تتحول إلى حجر مرصوف. احمل 6 بلوكات حجر مرصوف إلى المرآب B جنوب شرق الساحة وضعها كلها هناك.\n\n"
        "كل مرآب مجموعة. إذا كان البلوك ينتمي إلى المجموعة الأخرى فاكسره وانقله. "
        "فأسك الخشبي في حقيبتك. اتبع أعمدة النور واللافتات لتجد المرآبين."
    ),
}
BRIEF_BUTTON = {
    "en": "Start mission",
    "fr": "Commencer",
    "pt": "Comecar",
    "fa": "شروع ماموریت",
    "ar": "ابدأ المهمة",
}
BRIEF_HINT = {
    "en": "Step 1: break the 6 oak planks and 6 stone blocks in the Storage depot, west of the plaza.",
    "fr": "Etape 1 : casse les 6 planches en chene et les 6 blocs de pierre au depot, a l'ouest de la place.",
    "pt": "Etapa 1: quebre as 6 tabuas de carvalho e os 6 blocos de pedra no Deposito, a oeste da praca.",
    "fa": "گام ۱: ۶ تخته‌چوب بلوط و ۶ بلوک سنگ را در انبار، در غرب میدان، بشکن.",
    "ar": "الخطوة 1: اكسر 6 ألواح خشب البلوط و6 بلوكات حجر في المستودع غرب الساحة.",
}
WRONG_HINT = {
    "en": "Wrong set! Wood belongs in Garage A and stone belongs in Garage B. Break the wrong block to take it back.",
    "fr": "Mauvais ensemble ! Le bois va au Garage A et la pierre au Garage B. Casse le mauvais bloc pour le reprendre.",
    "pt": "Conjunto errado! Madeira vai para a Garagem A e pedra para a Garagem B. Quebre o bloco errado para pega-lo de volta.",
    "fa": "مجموعهٔ اشتباه! چوب به گاراژ A و سنگ به گاراژ B تعلق دارد. بلوک اشتباه را بشکن تا آن را پس بگیری.",
    "ar": "المجموعة الخاطئة! الخشب في المرآب A والحجر في المرآب B. اكسر البلوك الخاطئ لتستعيده.",
}
WOOD_DONE_HINT = {
    "en": "Step 2 done: all 6 oak planks are in Garage A! Now bring the 6 cobblestone blocks to Garage B.",
    "fr": "Etape 2 reussie : les 6 planches en chene sont dans le Garage A ! Porte maintenant les 6 blocs de pierre au Garage B.",
    "pt": "Etapa 2 concluida: as 6 tabuas de carvalho estao na Garagem A! Agora leve os 6 blocos de pedregulho para a Garagem B.",
    "fa": "گام ۲ انجام شد: هر ۶ تخته‌چوب در گاراژ A هستند! حالا ۶ سنگ‌فرش را به گاراژ B ببر.",
    "ar": "اكتملت الخطوة 2: كل ألواح الخشب الستة في المرآب A! الآن احمل بلوكات الحجر المرصوف الستة إلى المرآب B.",
}
DONE_TITLE = {
    "en": "Mission 1 complete!",
    "fr": "Mission 1 terminee !",
    "pt": "Missao 1 concluida!",
    "fa": "ماموریت ۱ کامل شد!",
    "ar": "اكتملت المهمة 1!",
}
DONE_BODY = {
    "en": (
        "Excellent work! Garage A holds the wood set and Garage B holds the stone set.\n\n"
        "Each garage is a set:\n"
        "- Set A = the 6 oak planks in Garage A.\n"
        "- Set B = the 6 cobblestone blocks in Garage B.\n\n"
        "The two sets share no block: their intersection is empty.\n\n"
        "Now look at the plaza floor. Two square rings overlap there: the wood ring and the stone ring. "
        "The blocks where the rings cross belong to both sets at once. That is an intersection.\n\n"
        "In the next mission you will work with sets that overlap."
    ),
    "fr": (
        "Excellent travail ! Le Garage A contient l'ensemble du bois et le Garage B l'ensemble de la pierre.\n\n"
        "Chaque garage est un ensemble :\n"
        "- Ensemble A = les 6 planches en chene du Garage A.\n"
        "- Ensemble B = les 6 blocs de pierre du Garage B.\n\n"
        "Les deux ensembles ne partagent aucun bloc : leur intersection est vide.\n\n"
        "Regarde maintenant le sol de la place. Deux anneaux carres s'y croisent : l'anneau de bois et l'anneau de pierre. "
        "Les blocs ou les anneaux se croisent appartiennent aux deux ensembles a la fois. C'est une intersection.\n\n"
        "Dans la prochaine mission, tu utiliseras des ensembles qui se croisent."
    ),
    "pt": (
        "Excelente trabalho! A Garagem A guarda o conjunto da madeira e a Garagem B o conjunto da pedra.\n\n"
        "Cada garagem e um conjunto:\n"
        "- Conjunto A = as 6 tabuas de carvalho da Garagem A.\n"
        "- Conjunto B = os 6 blocos de pedregulho da Garagem B.\n\n"
        "Os dois conjuntos nao tem bloco em comum: a intersecao e vazia.\n\n"
        "Agora olhe o chao da praca. Dois aneis quadrados se cruzam ali: o anel de madeira e o anel de pedra. "
        "Os blocos onde os aneis se cruzam pertencem aos dois conjuntos ao mesmo tempo. Isso e uma intersecao.\n\n"
        "Na proxima missao voce vai trabalhar com conjuntos que se cruzam."
    ),
    "fa": (
        "کارت عالی بود! گاراژ A مجموعهٔ چوب و گاراژ B مجموعهٔ سنگ را دارد.\n\n"
        "هر گاراژ یک مجموعه است:\n"
        "- مجموعهٔ A = ۶ تخته‌چوب بلوط در گاراژ A.\n"
        "- مجموعهٔ B = ۶ سنگ‌فرش در گاراژ B.\n\n"
        "این دو مجموعه هیچ بلوک مشترکی ندارند: اشتراک آن‌ها تهی است.\n\n"
        "حالا به زمین میدان نگاه کن. دو حلقهٔ مربعی آنجا روی هم افتاده‌اند: حلقهٔ چوب و حلقهٔ سنگ. "
        "بلوک‌هایی که حلقه‌ها در آن‌ها هم را قطع می‌کنند هم‌زمان به هر دو مجموعه تعلق دارند. این همان اشتراک است.\n\n"
        "در ماموریت بعدی با مجموعه‌هایی کار می‌کنی که اشتراک دارند."
    ),
    "ar": (
        "عمل رائع! المرآب A يحتوي مجموعة الخشب والمرآب B يحتوي مجموعة الحجر.\n\n"
        "كل مرآب هو مجموعة:\n"
        "- المجموعة A = ألواح الخشب الستة في المرآب A.\n"
        "- المجموعة B = بلوكات الحجر المرصوف الستة في المرآب B.\n\n"
        "لا تشترك المجموعتان في أي بلوك: تقاطعهما فارغ.\n\n"
        "انظر الآن إلى أرض الساحة. هناك حلقتان مربعتان متداخلتان: حلقة الخشب وحلقة الحجر. "
        "البلوكات التي تتقاطع فيها الحلقتان تنتمي إلى المجموعتين معًا. هذا هو التقاطع.\n\n"
        "في المهمة التالية ستتعامل مع مجموعات لها تقاطع."
    ),
}
DONE_BUTTON = {
    "en": "Continue",
    "fr": "Continuer",
    "pt": "Continuar",
    "fa": "ادامه",
    "ar": "متابعة",
}
DONE_HINT = {
    "en": "Mission 1 complete: the wood and stone sets are sorted!",
    "fr": "Mission 1 terminee : les ensembles du bois et de la pierre sont tries !",
    "pt": "Missao 1 concluida: os conjuntos de madeira e pedra estao separados!",
    "fa": "ماموریت ۱ کامل شد: مجموعه‌های چوب و سنگ مرتب شدند!",
    "ar": "اكتملت المهمة 1: رُتّبت مجموعتا الخشب والحجر!",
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
        "name": "Mission 1: brief and wooden pickaxe",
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
            'if blocks.count(12, 65, -14, 21, 65, -7, "cobblestone") > 0 '
            'or blocks.count(12, 65, 6, 21, 65, 13, "oak_planks") > 0: '
            f"panel.small({rasa_text(WRONG_HINT)}, 6)"
        ),
        "enabled": True,
    },
    {
        "id": "sets-city-mission-1-wood-done",
        "name": "Mission 1: step 2 done, the wood is in Garage A",
        "source": (
            'if blocks.count(-20, 65, -8, -18, 65, -7, "oak_planks") == 0 '
            'and blocks.count(12, 65, -14, 21, 65, -7, "oak_planks") == 6 '
            'and blocks.count(12, 65, -14, 21, 65, -7, "cobblestone") == 0: '
            f"panel.small({rasa_text(WOOD_DONE_HINT)}, 8)"
        ),
        "enabled": True,
    },
    {
        "id": "sets-city-mission-1-complete",
        "name": "Mission 1: both sets are sorted",
        "source": (
            'if blocks.count(-20, 65, -8, -18, 65, -7, "oak_planks") == 0 '
            'and blocks.count(-20, 65, -4, -18, 65, -3, "stone") == 0 '
            'and blocks.count(12, 65, -14, 21, 65, -7, "oak_planks") == 6 '
            'and blocks.count(12, 65, -14, 21, 65, -7, "cobblestone") == 0 '
            'and blocks.count(12, 65, 6, 21, 65, 13, "cobblestone") == 6 '
            'and blocks.count(12, 65, 6, 21, 65, 13, "oak_planks") == 0: '
            f"panel.big({rasa_text(DONE_TITLE)}, {rasa_text(DONE_BODY)}, {rasa_text(DONE_BUTTON)}); "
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
print(
    f"Wrote {OUT} ({len(boxes)} boxes, {len(blocks)} blocks, "
    f"{len(dummies)} dummies, {len(rules)} rules)"
)
