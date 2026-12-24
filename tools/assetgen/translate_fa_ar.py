#!/usr/bin/env python3
"""Builds tools/assetgen/fa_ar_all.json: Persian and Arabic texts for every key of en.ron.

The manual texts of make_fa_ar_lang.py and fa_ar_extra.py are kept. Every other key is
translated through the public Bing translator (tools/assetgen/mt.py), with the placeholders
`{name}` and the glossary terms left untouched. Long texts are split into pieces that fit a
request. The cache is written after every batch, so a stopped run continues where it left off.
make_fa_ar_lang.py reads the JSON and writes assets/lang/fa.ron and ar.ron, offline.

Run from the repository root:
    python3 tools/assetgen/translate_fa_ar.py
"""

import json
import re
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from make_fa_ar_lang import ENTRY, T
from mt import BUDGET, run_parallel

LANG = ROOT / "assets/lang"
OUT = Path(__file__).resolve().parent / "fa_ar_all.json"
LIMIT = 780
WORKERS = 6

# Terms the machine translation must keep consistent with the math game and the manual table.
GLOSSARY = {
    "Sets City": ("شهر مجموعه‌ها", "مدينة المجموعات"),
    "Break Access Tool": ("ابزار شکستن", "أداة الكسر"),
    "Put Access Tool": ("ابزار گذاشتن", "أداة الوضع"),
    "Oak Planks": ("تخته‌های چوب بلوط", "ألواح خشب البلوط"),
    "Oak Log": ("تنهٔ بلوط", "جذع بلوط"),
    "Hewn Stone": ("سنگ تراشیده", "حجر منحوت"),
    "Purple Wool": ("پشم بنفش", "صوف بنفسجي"),
    "Yellow Wool": ("پشم زرد", "صوف أصفر"),
    "Cobblestone": ("سنگ‌فرش", "حجر مرصوف"),
    "Rulebook": ("کتاب قوانین", "كتاب القواعد"),
    "Barrier": ("سد", "حاجز"),
}
GLOSSARY_SORTED = sorted(GLOSSARY, key=len, reverse=True)


def prepare(text):
    """Replaces placeholders and glossary terms with sentinels; returns the text and both."""
    used = {}
    placeholders = []

    def keep(match):
        token = f"⟦P{len(placeholders)}⟧"
        placeholders.append(match.group(0))
        return token

    text = re.sub(r"\{[^}]*\}", keep, text)
    for term in GLOSSARY_SORTED:
        if term in text:
            token = f"⟦G{len(used)}⟧"
            used[token] = term
            text = text.replace(term, token)
    return text, (used, placeholders)


def restore(text, sentinels, target):
    used, placeholders = sentinels
    for index, placeholder in enumerate(placeholders):
        text = text.replace(f"⟦P{index}⟧", placeholder)
    for token, term in used.items():
        text = text.replace(token, GLOSSARY[term][target])
    return text


def unescape(value):
    return json.loads(f'"{value}"')


def params(text):
    return sorted(re.findall(r"\{[^}]*\}", text))


def split_text(text, limit=LIMIT):
    """Splits a long text into pieces of at most `limit` characters: (piece, joiner before it)."""
    if len(text) <= limit:
        return [(text, "")]
    pieces = []
    lines = text.split("\n")
    for line_index, line in enumerate(lines):
        line_joiner = "\n" if line_index else ""
        if len(line) <= limit:
            pieces.append((line, line_joiner))
            continue
        sentences = [sentence for sentence in re.split(r"(?<=[.!?])\s+", line) if sentence]
        current = ""
        first = True
        for sentence in sentences:
            candidate = f"{current} {sentence}" if current else sentence
            if len(candidate) <= limit:
                current = candidate
                continue
            if current:
                pieces.append((current, line_joiner if first else " "))
                first = False
                current = ""
            rest = sentence
            while len(rest) > limit:
                cut = rest.rfind(" ", 0, limit)
                if cut <= 0:
                    cut = limit
                pieces.append((rest[:cut], line_joiner if first else " "))
                first = False
                rest = rest[cut:].lstrip()
            current = rest
        if current:
            pieces.append((current, line_joiner if first else " "))
    return pieces


def save(cache):
    temporary = OUT.with_suffix(".json.tmp")
    temporary.write_text(
        json.dumps(cache, ensure_ascii=False, indent=0, sort_keys=True), encoding="utf-8"
    )
    temporary.replace(OUT)


def main():
    entries = {}
    order = []
    for line in (LANG / "en.ron").read_text(encoding="utf-8").splitlines():
        match = ENTRY.match(line)
        if match:
            entries[match.group(1)] = unescape(match.group(2))
            order.append(match.group(1))
    cache = {}
    if OUT.exists():
        cache = json.loads(OUT.read_text(encoding="utf-8"))
    done = {
        key
        for key, pair in cache.items()
        if isinstance(pair, dict) and pair.get("fa") and pair.get("ar")
    }
    todo = [
        key
        for key in order
        if key not in T and key not in done and re.search(r"[A-Za-z]", entries[key])
    ]
    print(
        f"{len(order)} keys, {len(T)} manual, {len(todo)} to translate, {len(done)} cached",
        flush=True,
    )
    # One unit is one piece of one key; a long key has many units, kept in one batch.
    groups = []
    for key in todo:
        pieces = split_text(entries[key])
        group = [
            (key, index, len(pieces), piece, joiner)
            for index, (piece, joiner) in enumerate(pieces)
        ]
        groups.append((group, sum(len(unit[3]) + 6 for unit in group)))
    batches = []
    current = []
    size = 0
    for group, length in groups:
        if current and size + length > BUDGET:
            batches.append(current)
            current = []
            size = 0
        current.extend(group)
        size += length
    if current:
        batches.append(current)
    prepared_batches = []
    tasks = []
    for number, batch in enumerate(batches):
        prepared = [(unit, *prepare(unit[3])) for unit in batch]
        prepared_batches.append(prepared)
        texts = [text for _, text, _ in prepared]
        for code in ("fa", "ar"):
            tasks.append(((number, code), texts, code))
    started = time.time()
    completed = 0
    total = len(tasks)
    for (number, code), parts in run_parallel(tasks, workers=WORKERS, budget=BUDGET):
        if parts is None:
            continue
        target = 0 if code == "fa" else 1
        prepared = prepared_batches[number]
        pieces = {}
        touched = []
        for (unit, source, sentinels), part in zip(prepared, parts):
            key = unit[0]
            text = restore(part, sentinels, target)
            if not source.startswith(" ") and not source.endswith(" "):
                text = text.strip()
            pieces[(key, unit[1])] = (text, unit[4])
            if key not in touched:
                touched.append(key)
        for key in touched:
            count = next(unit[2] for unit in batches[number] if unit[0] == key)
            assembled = "".join(
                pieces[(key, index)][0] + pieces[(key, index)][1]
                if index
                else pieces[(key, index)][0]
                for index in range(count)
            )
            if params(assembled) != params(entries[key]):
                print(f"placeholder mismatch in {key} ({code}); keeping English", flush=True)
                assembled = entries[key]
            cache.setdefault(key, {})[code] = assembled.strip()
        save(cache)
        completed += 1
        if completed % 10 == 0 or completed == total:
            elapsed = time.time() - started
            print(f"task {completed}/{total} · {elapsed:.0f}s", flush=True)
    for key in T:
        fa, ar = T[key]
        cache[key] = {"fa": fa, "ar": ar}
    for key in order:
        if key not in cache or not {"fa", "ar"} <= set(cache[key]):
            cache[key] = {"fa": entries[key], "ar": entries[key]}
    save(cache)
    missing = [key for key in order if not cache[key].get("fa") or not cache[key].get("ar")]
    same = [
        key
        for key in order
        if cache[key]["fa"] == entries[key] or cache[key]["ar"] == entries[key]
    ]
    print(
        f"Wrote {OUT.name}: {len(cache)} keys, {len(missing)} missing, {len(same)} identical to English"
    )


if __name__ == "__main__":
    main()
