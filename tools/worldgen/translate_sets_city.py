#!/usr/bin/env python3
"""Fills tools/worldgen/sets_city_i18n.json with the French, Portuguese, Persian and Arabic
texts of the English mission texts in sets_city_texts.py.

Block identifiers, set braces, math symbols and names stay as they are; the rest goes through
the public Bing translator (tools/assetgen/mt.py). The cache is saved after every batch, so a
stopped run continues where it left off.

Run from the repository root:
    python3 tools/worldgen/translate_sets_city.py
"""

import json
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools/assetgen"))
sys.path.insert(0, str(HERE))
from mt import BUDGET, run_parallel
from sets_city_texts import EN

OUT = HERE / "sets_city_i18n.json"
LANGUAGES = ("fr", "pt", "fa", "ar")
WORKERS = 4

# Names and words with one agreed text in every language.
GLOSSARY = {
    "Sets City": {
        "fr": "Cité des Ensembles",
        "pt": "Cidade dos Conjuntos",
        "fa": "شهر مجموعه‌ها",
        "ar": "مدينة المجموعات",
    },
}
KEEP_WORDS = sorted(["Alex", "Emily"], key=len, reverse=True)
# Block identifiers of sets and tasks stay in the content names of the game.
BLOCK_WORDS = sorted(
    [
        "oak_planks",
        "oak_log",
        "hewn_stone",
        "cobblestone",
        "gold_block",
        "diamond_block",
        "orange_wool",
        "purple_wool",
        "yellow_wool",
        "green_wool",
        "red_wool",
        "blue_wool",
    ],
    key=len,
    reverse=True,
)
SYMBOLS = "∈∉⊆∩∪∅\\"


def prepare(text):
    """Replaces braces, block names, math symbols and names with sentinels."""
    kept = []
    glossary_used = []

    def keep(value):
        token = f"⟦K{len(kept)}⟧"
        kept.append(value)
        return token

    def keep_brace(match):
        return keep(match.group(0))

    def keep_symbol(match):
        return keep(match.group(0))

    text = re.sub(r"\{[^{}]*\}", keep_brace, text)
    for word in BLOCK_WORDS + KEEP_WORDS:
        text = re.sub(rf"\b{re.escape(word)}\b", lambda m: keep(m.group(0)), text)
    text = re.sub(f"[{re.escape(SYMBOLS)}]", keep_symbol, text)
    for term in GLOSSARY:
        if term in text:
            token = f"⟦G{len(glossary_used)}⟧"
            glossary_used.append(term)
            text = text.replace(term, token)
    return text, (kept, glossary_used)


def restore(text, sentinels, target):
    kept, glossary_used = sentinels
    for index, value in enumerate(kept):
        text = text.replace(f"⟦K{index}⟧", value)
    for index, term in enumerate(glossary_used):
        text = text.replace(f"⟦G{index}⟧", GLOSSARY[term][target])
    return text


def save(cache):
    temporary = OUT.with_suffix(".json.tmp")
    temporary.write_text(
        json.dumps(cache, ensure_ascii=False, indent=1, sort_keys=True), encoding="utf-8"
    )
    temporary.replace(OUT)


def main():
    cache = json.loads(OUT.read_text(encoding="utf-8")) if OUT.exists() else {}
    todo = []
    for key, text in EN.items():
        for language in LANGUAGES:
            if not cache.get(key, {}).get(language):
                todo.append((key, language))
    print(f"{len(EN)} texts, {len(todo)} to translate", flush=True)
    prepared = {}
    for key, language in todo:
        prepared[(key, language)] = prepare(EN[key])
    # Group the texts by language in batches that fit one request.
    grouped = []
    for language in LANGUAGES:
        units = [(key, prepared[(key, language)][0]) for key, lang in todo if lang == language]
        if not units:
            continue
        current = []
        size = 0
        for key, text in units:
            length = len(text) + 6
            if current and size + length > BUDGET:
                grouped.append(((language, current[0][0], len(grouped)), current))
                current = []
                size = 0
            current.append((key, text))
            size += length
        if current:
            grouped.append(((language, current[0][0], len(grouped)), current))
    tasks = []
    for (language, first_key, _), units in grouped:
        tasks.append(((language, first_key, len(tasks)), [text for _, text in units], language))
    started = time.time()
    done = 0
    units_of = {}
    for (language, first_key, _), units in grouped:
        units_of[(language, first_key)] = units
    for task_id, parts in run_parallel(tasks, workers=WORKERS, budget=BUDGET):
        if parts is None:
            continue
        language, first_key, _ = task_id
        units = units_of[(language, first_key)]
        if len(parts) != len(units):
            print(f"batch {task_id}: {len(parts)} parts for {len(units)} texts", flush=True)
            continue
        for (key, _), part in zip(units, parts):
            text, sentinels = prepared[(key, language)]
            value = restore(part, sentinels, language).strip()
            if value:
                cache.setdefault(key, {})[language] = value
        save(cache)
        done += 1
        if done % 5 == 0 or done == len(tasks):
            print(f"batch {done}/{len(tasks)} · {time.time() - started:.0f}s", flush=True)
    missing = [
        (key, language)
        for key in EN
        for language in LANGUAGES
        if not cache.get(key, {}).get(language)
    ]
    print(f"Wrote {OUT.name}: {len(cache)} texts, {len(missing)} missing: {missing[:8]}")


if __name__ == "__main__":
    main()
