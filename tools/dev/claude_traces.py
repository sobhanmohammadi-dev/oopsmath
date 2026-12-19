#!/usr/bin/env python3
"""Sums up a file of the traces of the threads of `/claude` (`crates/client/src/solo/agent/trace.rs`).

    just claude-traces                 # the last session of the game folder .run/client-1
    just claude-traces FILE.jsonl      # a session given
    just claude-traces --dir DIR       # the last session of the traces in DIR

Prints, in Markdown: each thread (its part, title, answers, turns, time, tokens, cost, calls,
refusals and failures), then the tools of all threads by time spent, then the refusals and the
failures with their reasons.

The cost of an answer: its `cost_usd`. Traces written before the end lines told `total_cost_usd`
(December 2026) have in `cost_usd` what Claude Code tells, the total of the process since it
started (or since the conversation it resumed): their real cost is recomputed from the rises of
that total, thread by thread (`answer_costs`), and the sum the game showed is printed beside it.
An answer stopped midway (a stop, the world closed) tells no cost: its stop line has its tokens
and, once another answer told what a token costs, its cost estimated (`estimated`).
"""

import argparse
import json
import sys
from collections import defaultdict
from pathlib import Path

DEFAULT_DIR = Path(".run/client-1/agent/traces")


def last_file(folder: Path) -> Path:
    files = sorted(folder.glob("*.jsonl"), key=lambda f: f.stat().st_mtime)
    if not files:
        sys.exit(f"no traces in {folder}")
    return files[-1]


def read(path: Path) -> list[dict]:
    lines = []
    for number, line in enumerate(path.read_text().splitlines(), 1):
        if line.strip():
            try:
                lines.append(json.loads(line))
            except json.JSONDecodeError:
                print(f"line {number} is no JSON, left out", file=sys.stderr)
    return lines


def thousands(count: float) -> str:
    if count >= 1e6:
        return f"{count / 1e6:.1f}M"
    if count >= 1e3:
        return f"{count / 1e3:.1f}k"
    return str(int(count))


def answer_costs(ends: list[dict]) -> list[float]:
    """The cost of each answer of a thread, from its end lines in order.

    An end line that tells `total_cost_usd` has its own cost in `cost_usd`. An older one has the
    total of its process: within a process it only rises, so an answer costs the rise since the
    one before; a total lower than the one before is a new process, which starts from nothing.
    (A new process that resumed the conversation and took its total back rises too: counted as a
    rise, right.)
    """
    costs, last = [], 0.0
    for end in ends:
        cost = end.get("cost_usd", 0.0)
        if "total_cost_usd" in end:
            costs.append(cost)
            last = end["total_cost_usd"]
            continue
        costs.append(cost - last if cost >= last else cost)
        last = cost
    return costs


def summarize(lines: list[dict]) -> str:
    threads: dict[int, dict] = {}
    tools: dict[str, dict] = defaultdict(lambda: {"calls": 0, "refused": 0, "ms": 0, "longest": 0})
    refusals, failures = [], []
    ends: dict[int, list[dict]] = defaultdict(list)
    for line in lines:
        thread = threads.setdefault(
            line.get("thread", -1),
            {
                "role": line.get("role", "?"),
                "title": line.get("title", "?"),
                "answers": 0,
                "turns": 0,
                "ms": 0,
                "tokens": 0,
                "output": 0,
                "cost": 0.0,
                "shown": 0.0,
                "stopped": 0.0,
                "calls": 0,
                "refused": 0,
                "failures": 0,
                "stops": 0,
            },
        )
        event = line.get("event")
        if event == "call":
            thread["calls"] += 1
            tools[line["tool"]]["calls"] += 1
        elif event == "answer":
            tool = tools[line["tool"]]
            tool["ms"] += line.get("ms", 0)
            tool["longest"] = max(tool["longest"], line.get("ms", 0))
            if not line.get("ok", True):
                tool["refused"] += 1
                thread["refused"] += 1
                refusals.append((thread["title"], line["tool"], line.get("why", "")))
        elif event == "end":
            thread["answers"] += 1
            thread["turns"] += line.get("turns", 0)
            thread["ms"] += line.get("ms", 0)
            thread["output"] += line.get("output_tokens", 0)
            thread["tokens"] += sum(
                line.get(field, 0)
                for field in (
                    "input_tokens",
                    "cache_read_tokens",
                    "cache_write_tokens",
                    "output_tokens",
                )
            )
            thread["shown"] += line.get("cost_usd", 0.0)
            ends[line.get("thread", -1)].append(line)
        elif event == "fail":
            thread["failures"] += 1
            failures.append((thread["title"], line.get("why", "")))
        elif event == "stop":
            thread["stops"] += 1
            # an answer stopped midway: its tokens, and its cost estimated
            thread["stopped"] += line.get("cost_usd", 0.0)
            thread["output"] += line.get("output_tokens", 0)
            thread["tokens"] += sum(
                line.get(field, 0)
                for field in (
                    "input_tokens",
                    "cache_read_tokens",
                    "cache_write_tokens",
                    "output_tokens",
                )
            )
    for number, thread_ends in ends.items():
        threads[number]["cost"] = sum(answer_costs(thread_ends))
    for thread in threads.values():
        thread["cost"] += thread["stopped"]
        thread["shown"] += thread["stopped"]
    out = ["## Threads", ""]
    out.append("| # | part | title | answers | turns | time | tokens (written) | cost | calls (refused) | failures |")
    out.append("|---|---|---|---|---|---|---|---|---|---|")
    total = {"tokens": 0, "cost": 0.0, "shown": 0.0, "ms": 0}
    for number, thread in sorted(threads.items()):
        total["tokens"] += thread["tokens"]
        total["cost"] += thread["cost"]
        total["shown"] += thread["shown"]
        total["ms"] += thread["ms"]
        out.append(
            f"| {number} | {thread['role']} | {thread['title']} | {thread['answers']} | "
            f"{thread['turns']} | {thread['ms'] / 1000:.0f} s | {thousands(thread['tokens'])} "
            f"({thousands(thread['output'])}) | ${thread['cost']:.3f} | {thread['calls']} "
            f"({thread['refused']}) | {thread['failures']} |"
        )
    out += [
        "",
        f"All: {thousands(total['tokens'])} tokens, ${total['cost']:.3f}, "
        f"{total['ms'] / 1000:.0f} s of answers."
        + (
            f" (The game summed ${total['shown']:.3f}: totals of processes counted again.)"
            if abs(total["shown"] - total["cost"]) > 5e-4
            else ""
        ),
        "",
        "## Tools, by time spent",
        "",
        "| tool | calls | refused | total | mean | longest |",
        "|---|---|---|---|---|---|",
    ]
    for name, tool in sorted(tools.items(), key=lambda item: -item[1]["ms"]):
        mean = tool["ms"] / tool["calls"] / 1000 if tool["calls"] else 0
        out.append(
            f"| {name} | {tool['calls']} | {tool['refused']} | {tool['ms'] / 1000:.1f} s | "
            f"{mean:.1f} s | {tool['longest'] / 1000:.1f} s |"
        )
    if refusals:
        out += ["", "## Refusals", ""]
        out += [f"- {title} · `{tool}`: {why}" for title, tool, why in refusals]
    if failures:
        out += ["", "## Failures", ""]
        out += [f"- {title}: {why}" for title, why in failures]
    return "\n".join(out)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("file", nargs="?", type=Path)
    parser.add_argument("--dir", type=Path, default=DEFAULT_DIR)
    args = parser.parse_args()
    path = args.file or last_file(args.dir)
    print(f"# Traces of {path}\n")
    print(summarize(read(path)))


if __name__ == "__main__":
    main()
