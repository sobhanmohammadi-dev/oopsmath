# World MCP and AI tools

`world-mcp` is a small MCP server and command-line tool for building worlds with an AI or a
script. It edits a **world plan**, a JSON file that the game compiles into blocks, dummies,
access marks and Rasa rules. The crate is [`crates/world-mcp`](../../crates/world-mcp/); it
depends only on `rasa`, `serde` and `serde_json`, so it builds and runs without the game.

## The plan file

The same JSON format is read by `shared::world::plan` in the game:

```json
{
  "name": "My World",
  "boxes": [
    { "from": [-4, 64, -4], "to": [4, 64, 4], "block": "stone" }
  ],
  "blocks": [
    { "at": [0, 65, 0], "block": "oak_planks" }
  ],
  "dummies": [
    {
      "at": [2, 65, 2],
      "skin": "Miner",
      "animation": "wave",
      "texts": { "en": "Hello!", "fr": "Bonjour !" }
    }
  ],
  "breakable": [[0, 65, 0]],
  "placeable": [[1, 64, 0]],
  "rules": [
    {
      "id": "welcome",
      "name": "Welcome",
      "source": "if time.tick() < 40: panel.small(\"Hello!\", 5)",
      "enabled": true
    }
  ]
}
```

- `boxes` fill inclusive boxes; `blocks` place single cells. A block is a content name such as
  `oak_planks`, `stone`, `cobblestone` or `barrier`. `"air"` clears cells. Boxes run first, then
  blocks, then dummies; a dummy places its `dummy` block. A box is at most 128 blocks on a side
  and 262,144 cells in all. Cells go from height 0 to 512 and within 1024 of the origin on x and z.
- `dummies` take a built-in skin (`Wanderer`, `Miner`, `Gardener`, `Sailor`, `Scholar`, `Ranger`,
  `Smith`, `Baker`, `Guard`, `Courier`, `Healer`, `Fisher`), an animation (`idle`, `wave`, `bow`,
  `cheer`, `dance`, `point`) and texts by language code. A dummy shows its text over its head and
  opens its panel when clicked.
- `breakable` and `placeable` are the cells marked for the Break Access Tool and the Put Access
  Tool in practice mode. A practice world lets the player break only marked cells and place only
  on marked cells. At most 4096 cells of each kind.
- `rules` are Rasa rules, with the same fields as in `places.ron`. The game checks them every
  second; see [Rasa](rasa.md) for the language, every query and every action. `world-mcp`
  checks each rule with the Rasa parser before it saves it.

## Load a plan in the game

A plan takes every place a RON template takes:

- Start a new world: the game looks for templates in the assets in this order and uses the
  first found: `world.plan.json`, `world.ron`, `world-builder.ron`, in
  `assets/content/`, `assets/content/rustcraft/` and `assets/`. The first map of the game,
  **Sets City**, is `assets/content/world.plan.json`.
- Start a new world from a plan the AI tools wrote: on the Singleplayer screen, open **New
  world** and type the file in the **World plan file (optional)** field (for example
  `plan.json`, or a full path). The game looks in the current folder, the game folder, its
  saves, `assets/content/` and `assets/`; leave the field empty to use the default template.
  If the file is not there, the field shows an error and the screen stays open.
- Open it in the world builder to change it:
  `just play --world-builder assets/content/world.plan.json`. `Ctrl+S` exports the result as
  a RON template as usual.
- A world made from a plan is played in **Practice** mode; in the builder it is Creative.

To build a plan yourself, use the tools below, or run the generator of Sets City:
`python3 tools/worldgen/sets_city.py`.

## MCP server

Build once:

```sh
cargo build -p world-mcp
```

The binary is `target/debug/world-mcp` (or `target/release/world-mcp`). It speaks MCP over
stdio, one JSON-RPC message on each line. Point it at your plan with `--plan`; without it, it
uses `world.plan.json` in the current folder.

Claude Code:

```sh
claude mcp add rustcraft-world -- /absolute/path/to/target/debug/world-mcp serve --plan /absolute/path/to/world.plan.json
```

Any MCP client that starts a stdio server with a command, arguments and environment works the
same way: command `world-mcp`, arguments `serve --plan <file>`. The server answers:

- `initialize`, `ping`, `tools/list`, `tools/call` (and ignores notifications such as
  `notifications/initialized`).
- A tool result has `content` with one text block of JSON, `structuredContent` with the same
  JSON value, and `isError` when the tool failed.

## Command line

The same tools can be called without an MCP client:

```sh
world-mcp tools
world-mcp call fill_box '{"from": [-4, 64, -4], "to": [4, 64, 4], "block": "stone"}' --plan world.plan.json
world-mcp call set_block '{"at": [0, 65, 0], "block": "oak_planks"}' --plan world.plan.json
world-mcp call plan_summary '{}' --plan world.plan.json
```

`call` prints the JSON result and exits with status 1 and a message on error.

## Tools

| Tool | Arguments | What it does |
|------|-----------|--------------|
| `plan_summary` | none | The name, bounds, counts and rule ids of the plan. |
| `set_block` | `at`, `block` | Places one block at `[x, y, z]`; `air` clears the cell. Replaces an earlier single block at the same cell. |
| `fill_box` | `from`, `to`, `block` | Adds a box of blocks, both corners included. |
| `clear_box` | `from`, `to` | Adds a box of `air`: clears those cells. |
| `add_dummy` | `at`, `skin?`, `animation?`, `texts?` | Places or replaces a dummy at `at`. `texts` maps language codes to texts. |
| `mark_break` | `from`, `to` | Adds the cells of the box to `breakable`. |
| `mark_place` | `from`, `to` | Adds the cells of the box to `placeable`. |
| `list_rules` | none | Lists the rules with id, name, enabled and source. |
| `add_rule` | `source`, `name?`, `id?`, `enabled?` | Checks the Rasa source and adds a rule. The id comes from `id`, else from the name; a repeated id gets a suffix. |
| `update_rule` | `id`, `source?`, `name?`, `enabled?` | Changes a rule; checks a new source before saving. |
| `remove_rule` | `id` | Removes a rule. |
| `validate_rasa` | `source` | Checks that a rule parses; returns `{ "ok": true }` or the error with its position. |
| `save_plan` | `path?` | Saves the plan to its file or to another file. |
| `load_plan` | `path` | Copies another plan JSON file into the current plan file. |

A point is `[x, y, z]` or `{"x": 1, "y": 64, "z": 1}`. Every tool except the read-only ones
saves the plan file before it returns.

## Workflow for an AI

1. Start with `plan_summary` and `list_rules`.
2. Read the content names your plan needs: blocks are the keys under `blocks` in
   `assets/content/rustcraft/*.ron` (for example `oak_planks`, `stone`, `grass`, `lantern`).
3. Build with `fill_box` and `set_block`. The player spawns at the centre of the origin column,
  standing at height 64 in a Void world: place the ground at `y = 64` around `x = 0, z = 0`.
4. Add `dummies` with the mission text, then `mark_break` and `mark_place` for the cells of a
  practice puzzle.
5. Add missions as Rasa rules with `add_rule`. Check the result with `validate_rasa` and test
   counts with `blocks.count` (for example
   `if blocks.count(10, 65, -11, 16, 65, -5, "oak_planks") == 6: panel.big("Done!", "The set is complete.", "Continue")`).
6. Load the plan in the game or run `just play --world-builder <plan>` to see it.

## Sets City

`assets/content/world.plan.json` is built by `tools/worldgen/sets_city.py` (with the texts of
`tools/worldgen/sets_city_texts.py` and the translations of `tools/worldgen/sets_city_i18n.json`).
It is a walled city: a ring road, a plaza with a fountain, market stalls, houses, lamps, trees,
lantern towers at the four corners of the wall, and a hidden barrier in every gate. Grass,
hills, ponds and forest surround the city for 360 blocks past its wall, so the Void is never in
view, and the player cannot walk past the barrier on the wall line.

In the academy at the middle there are 25 rooms in a 5 by 5 grid, joined by 24 doors of barrier
blocks that start closed. The 23 missions of the set-theory course fill the rooms from the
spawn to the graduation hall: 6 stages on sets and their properties, 3 on membership (with the
symbols ∈ and ∉ and a gate that checks the blocks the player carries), 4 on subsets (⊆), 3 on
intersection (∩), 4 on union (∪) and 3 on difference (`A \ B`). Each mission has its own dummies,
blocks, floor paint, access marks and rules; a room's exit door opens only when the mission
is complete. The last room before the graduation hall is the gallery, and the graduation room's
rule opens the barrier in the city's east gate. The mission texts are in English, French,
Portuguese, Persian and Arabic, and each door stays closed until the stage that leads to it is
complete. Its Rasa is described in [Rasa: Sets City](rasa.md#sets-city-the-academy-of-sets).
