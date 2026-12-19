# Run the bench of /claude

The bench (`crates/client/src/solo/agent/bench/`) measures `/claude` as a player uses it: each request of
`crates/client/src/solo/agent/bench/cases.ron` (a small wooden house, a watchtower, a paved road, a forest, a
village, a pickaxe or a diamond from nothing, a night to survive, questions...) is typed by the
player of a world generated from a fixed seed, standing at its origin, with the Claude Code of the
computer, which must be installed and signed in. The server runs with no game: the bench plays the
player (inputs of a player who stands) and draws the pictures the threads ask for with `look`
itself (`crates/client/src/solo/agent/sketch.rs`). Each request is then scored:

- **its goal**: the checks of the request, read on the world at the end (the blocks changed, laid,
  how tall and wide; what the player or a body of Claude holds; whether anyone died; whether
  Claude answered);
- **its time**: in seconds of real time and in ticks of the world;
- **its cost**: the tokens and the dollars of all its threads, their calls of tools and the
  refused ones (the traces of the threads, `crates/client/src/solo/agent/trace.rs`);
- **a judge**: Claude Code given three pictures of the work (from above, then from two opposite
  corners up high) and the brief of the request, which answers a mark out of 10, why, and the
  faults it sees.

The score of a request is half the share of its checks that held and half the judge's mark (all the
checks when there is no judge), from 0 to 100.

```sh
just claude-bench                          # every request, the default models
just claude-bench smoke                    # the short set (5 requests)
just claude-bench house,tower sonnet       # two requests, every part on Sonnet
just claude-bench build haiku haiku        # the tag build, Haiku for the parts and the judge
CLAUDE_BENCH_SPEED=4 just claude-bench night   # the world 4 times faster than real time
CLAUDE_BENCH_MODELS="claude=opus,agents=sonnet,inspector=haiku" just claude-bench smoke
CLAUDE_BENCH_MODELS="agents=haiku" just claude-bench smoke sonnet   # Haiku agents, the rest on Sonnet
```

The arguments: the requests (ids or tags, by commas; all if empty), the model of every part
(`claude --model`; empty for the default of the CLI), the model of the judge. The environment:

- `CLAUDE_BENCH_MODELS`: the model of a part, over that of every part: `claude=<model>`,
  `agents=<model>`, `inspector=<model>`, by commas; a part it does not name keeps the model of
  every part. A name that is no part stops the bench before it runs.
- `CLAUDE_BENCH_SPEED` (ticks of the world per real tick: 1 by default, 0 as fast as it can).
- `CLAUDE_BENCH_NO_JUDGE`, `CLAUDE_BENCH_NO_INSPECTION` (the inspector is on by default, as in the
  game).
- `CLAUDE_BENCH_INSPECT_FROM` (the fewest blocks of a work inspected) and
  `CLAUDE_BENCH_DIRECT_CELLS` (the largest build Claude lays itself, 0 to hand every build to an
  agent): the `inspect_from` and `direct_cells` of `claude.json`, the game's defaults if unset.
- `CLAUDE_BENCH_OUT` (the folder of the report), `CLAUDE_BENCH_PROGRAM` (a stand-in for
  `claude`).

It writes `target/claude-bench/<date>/`:

- `report.md`: the models of the parts, the totals (the threads' tokens and cost, the judge's,
  and the cost in all), a line per request (reached, score, judge, time, tokens, cost, calls),
  then each request's checks, verdict (with what the judge cost), what Claude said, and its
  pictures. The cost of a request is that of its threads; the judge's is counted apart;
- `report.json`: the same, for a script that compares two runs;
- `<request>/`: `top.jpg`, `south-east.jpg`, `north-west.jpg`, `trace.jsonl` (every call, answer and
  end of each thread), `outcome.json`.

The report is written after each request: a run cut short keeps what it did.

## Why the pictures are drawn by the server

The pictures of `look` are drawn by the game of the player, which the bench does not run: a
headless game needs a GPU, a compositor, and some 2 GB of memory beside the server. The server draws
them instead with a ray cast through the blocks it holds: each block the mean colour of its texture,
tinted as the world tints it, its faces shaded by their side, the far ones in the haze. They show a
building's shape, its size, its materials and where it stands, which is what the judge marks; not
the textures, the light nor the models of the mobs. The judge is told so.

## Reading it

A change of a prompt (`crates/client/src/solo/agent/guide.rs`), of a tool or of a model is measured by running
the same requests before and after, on the same seed: the score, the share reached and the tokens
should go the right way. The results of Claude vary from a run to the next: compare means over
several requests, not one request once. A request that timed out with threads at work says so.

The bench costs tokens: `smoke` is five short requests; the survival ones (`pickaxe`, `wood`,
`diamond`, `night`) run 15 to 45 minutes each.

## Its tests

`cargo test -p server --lib agent::bench::` runs a request with a stand-in for `claude` on a flat
world (a box of planks built over the bridge, a judge that answers its mark), and checks that every
check of `cases.ron` names blocks and items of the game.
