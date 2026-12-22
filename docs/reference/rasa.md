# Rasa: the rulebook language

Rasa is the small language of the rulebook of a world. One rule is one `if` statement: when
its condition is true, it runs its actions. For example:

```text
if block.getid(62, 82, 12).lowers() == "grass": block.destroy([0, 0, 10], [0, 0, 0])
```

Rasa is its own crate, [`crates/rasa`](../../crates/rasa/): it needs only `serde` and knows
nothing of the game. The game plugs itself in through calls such as `block.getid` and
`panel.big`; the crate gives the syntax, the values, the evaluator and the rule format. To
improve the language itself, edit `crates/rasa` and run `cargo test -p rasa`.

## Where rules live

- The **Rulebook** item opens the editor with a right click while it is in your hand.
  The editor lists the rules with Edit and Delete, and Add rule opens a form with the name and
  the Rasa source. A rule is checked as you save it, and an error shows where it is wrong.
- The rules belong to the world: they are saved in the world's `places.ron` under `rules`,
  and an exported `world-builder.ron` template carries them into new worlds.
- On the server, every enabled rule is checked once a second (every 20 ticks), in the order
  the rulebook lists them. A rule's actions run **once**, when its condition goes from false to
  true; they run again only after the condition became false and true again.
- A rule that does not parse is skipped by the server, and a runtime error stops the rest of
  that rule's actions for that run and is logged. The editor never keeps a rule whose source
  does not parse.
- A rulebook holds at most 256 rules. A rule name is at most 120 characters, its source at
  most 4000.

## Syntax

A rule is:

```text
if <condition>: <action> [; <action> ...] [;]
```

- The **condition** is one expression that must be true or false.
- After the colon come one or more **actions**, which are calls such as `block.destroy(...)`.
  Actions are separated by `;`; a `;` before the end is allowed.
- Words are `if`, `and`, `or`, `not`, `true` and `false`. Names (of namespaces, functions,
  methods and map keys) are letters, digits and `_`, starting with a letter or `_`.
- Line comments start with `//` and run to the end of the line.
- Whitespace, including new lines, only separates tokens: a whole rule can span several lines.

### Values

| Kind | Written as | Notes |
|------|------------|-------|
| Number | `0`, `62`, `-3`, `1.5` | Whole and decimal numbers; numbers are compared and computed as usual. |
| Text | `"grass"`, `"Hello\nworld"` | Escapes: `\n`, `\t`, `\r`, `\"`, `\\`; any other escaped character is itself. |
| Boolean | `true`, `false` | A condition must give a boolean. |
| List | `[0, 0, 10]`, `[]` | Values in order, indexed from 0 in the documentation examples. |
| Map | `{en: "Hello", fr: "Bonjour"}` | Keys are names (no quotes, no `-`); values are any expression. |

A **cell** is a position in the world. Where a function takes a cell, both forms work:

- three numbers: `block.getid(62, 82, 12)`
- a list of three numbers: `block.getid([62, 82, 12])`
- a map `{x: 62, y: 82, z: 12}` where a cell alone is expected

### Operators

From the weakest to the strongest binding:

1. `or` — true when either side is true; the right side is not evaluated when the left is true.
2. `and` — true when both sides are true; the right side is not evaluated when the left is false.
3. `not` — flips a boolean (`not panel.input(...)`).
4. `==`, `!=` — equality of any two values; `<`, `<=`, `>`, `>=` — two numbers or two texts.
5. `+`, `-` — add two numbers or join two texts with `+`; subtract two numbers.
6. `*`, `/` — multiply and divide numbers; dividing by zero is an error.
7. Unary `-` and calls.

A single `=` is not an operator: comparing is always `==`.

### Methods on values

These methods are part of the Rasa crate and never reach the game:

| Call | On | Result |
|------|----|--------|
| `.lowers()` | text | the text in lower case |
| `.uppers()` | text | the text in upper case |
| `.trim()` | text | the text without spaces at its ends |
| `.length()` | text or list | the number of characters or items |
| `.contains(x)` | text or list | whether the text has the text `x` as a part, or the list has the value `x` |
| `.starts_with(x)` | text | whether the text begins with `x` |
| `.ends_with(x)` | text | whether the text ends with `x` |
| `.join(sep)` | list of texts | the items joined by the text `sep` |

Example: `block.getid(62, 82, 12).lowers() == "grass"` reads the block at 62, 82, 12 and
compares its name, in lower case, with `"grass"`.

### Texts in several languages

Where the documentation says **texts**, the argument may be:

- one text, shown in English only: `"Find the key"`
- a map of language codes to texts: `{en: "Find the key", fr: "Trouve la clé", pt: "Ache a chave"}`

The client shows the text of the language of the game (`en`, `fr`, `pt`, ...), and falls back
to `en` when it has no text for that language. A text is at most 2000 characters; empty texts
and unknown language codes are left out.

## Queries (in a condition)

A query asks something about the world. It never changes the world.

| Call | Result | What it does |
|------|--------|--------------|
| `block.getid(x, y, z)` | text | The content name of the block at the cell, such as `"grass"` or `"oak_log"`. An empty cell or a cell whose chunk is not loaded is `"air"`. |
| `block.is(x, y, z, "grass")` | boolean | Whether the block at the cell has this content name (case does not matter). |
| `blocks.count(x1, y1, z1, x2, y2, z2, "oak_planks")` | number | How many blocks of that content name are in the inclusive box, counting both corners. `blocks.count([x1, y1, z1], [x2, y2, z2], "stone")` works too. The name `"any"`, `"*"` or `""` counts every block that is not air; `"air"` counts no block. A side of the box is at most 64 blocks. This is how a mission checks that the blocks of a set were moved: see [Sets City](#sets-city-sorting-blocks-into-sets). |
| `time.tick()` | number | The tick of the server; the world runs at 20 ticks a second. |
| `player.count()` | number | How many players are in the world. |
| `player.holds("stone")` | boolean | Whether any player has the item in its inventory. `player.holds("stone", "Alex")` checks one player by name. |
| `mob.count()` | number | How many creatures are alive, arrows and other projectiles left out. `mob.count("zombie")` counts one kind; the key is the content name of the kind. |
| `player.answer()` | text | The last text a player typed in an `panel.input` panel. |
| `player.chosen()` | text | The last block name a player chose in a `panel.choose_block` panel. |
| `panel.input(options, "expected")` | boolean | Asks the players to type an answer. See below. |
| `panel.choose_block(options, allowed)` | boolean | Asks the players to choose a block. See below. |

### Asking a player: `panel.input` and `panel.choose_block`

These two queries open a large panel and are **false until a player answers correctly**. They
are usually part of a bigger condition, so that the panel only opens when the moment is right:

```text
if block.is(0, 64, 0, "oak_planks") and panel.input({title: "The gate", body: {en: "What is 2 + 2?", fr: "Combien font 2 + 2 ?"}, submit: "OK"}, "4"):
    player.give("diamond", 1)
```

- `options` is a map with the optional keys `title`, `body` and `submit` (for `panel.input`),
  or `title` and `body` (for `panel.choose_block`). Each value is **texts**.
- `panel.input(options, expected)` opens a panel with a text field and a submit button.
  The answer is compared with `expected` after trimming spaces at its ends, ignoring case
  (`"Grass"` matches `"grass"`). A wrong answer closes the panel and the rule asks again at
  its next check; a right one makes the query true, and the rule's actions run.
- `panel.choose_block(options, allowed)` opens a panel listing blocks to choose from, with a
  search field. `allowed` is a list of content names such as `["stone", "oak_log"]`; an empty
  list `[]` offers every block of the game. The chosen name must be a block of the game and,
  when `allowed` is not empty, one of `allowed`. A wrong choice closes the panel and the rule
  asks again; a right one makes the query true.
- In the actions of the rule, `player.answer()` gives the text typed and `player.chosen()`
  gives the chosen block name.
- The first answer of any player decides for the panel; the panel closes for everyone. Each
  rule and each `panel.*` call in it remembers its own answer.

A condition that starts with a panel query opens the panel as soon as the rule runs, because
the condition is checked from left to right.

## Actions

An action changes the world or shows something to the players.

| Call | What it does |
|------|--------------|
| `block.put(x, y, z, "stone")` | Puts the block with this content name at the cell. `block.put([x, y, z], "stone")` works too, and `block.set` is the same action. `"air"` or `"empty"` removes the block. The cell's chunk must be loaded. |
| `block.destroy(from, to)` | Removes every block in the box from `from` to `to`, both cells included, in any order: `block.destroy([0, 0, 10], [0, 0, 0])` or `block.destroy(0, 0, 10, 0, 0, 0)`. At most 64 blocks on each side. Everything that is not a block goes with it: signs, dummies, displays, banners and the access marks of the cells. No item drops. |
| `dummy.spawn(cell, "skin", "animation", texts)` | Puts a saved dummy block at the cell with its skin (a built-in skin name such as `"Miner"`), one of the animations `idle`, `wave`, `bow`, `cheer`, `dance`, `point` (an unknown one is `idle`), and its **texts** shown above its head. `dummy.spawn(x, y, z, "skin", "animation", texts)` works too. The dummy is locked, so a right click only shows it. |
| `mob.spawn("kind", cell)` | Spawns a creature of this content kind at the cell, such as `"sheep"`, `"zombie"` or a boss. `mob.spawn("kind", x, y, z)` works too. An unknown kind is an error. |
| `player.give("item", count)` | Gives `count` of an item to every player; `player.give("stone", 8, "Alex")` gives them to one player by name. `count` is 1 when left out, and at most 4096; what does not fit in the inventory falls at the feet of the player. |
| `panel.small(texts, seconds)` | Shows a small panel at the top left, like a tutorial hint, for `seconds` seconds: `panel.small({en: "The door is open!"}, 5)`. Without a duration it stays 5 seconds; the duration is kept between 0.5 and 600 seconds. |
| `panel.big(title, body, button)` | Shows a large panel in the middle of the screen with a title, a scrollable body and a button labelled `button` (each **texts**). It stays until a player presses the button. |

A large panel opened by `panel.big` is answered with the button; its answer only closes it.
The panels of `panel.input` and `panel.choose_block` are answered by their submit button or
by clicking a block.

## Examples

Destroy a boulder when a button block is stone:

```text
if block.getid(4, 65, 4) == "stone": block.destroy([0, 64, 0], [8, 70, 8])
```

Replace a block and tell every player:

```text
if block.is(10, 64, 10, "gold_block"):
    panel.small({en: "The gold is ours!", fr: "L'or est à nous !", pt: "O ouro é nosso!"}, 5);
    block.put([10, 64, 10], "diamond_block")
```

Ask a question and reward a right answer with a dummy:

```text
if player.count() > 0 and panel.input({title: "Riddle", body: {en: "What falls but never breaks?", fr: "Qu'est-ce qui tombe sans jamais se briser ?"}, submit: "Answer"}, "rain"):
    dummy.spawn([2, 65, 2], "Miner", "wave", {en: "You are right!", fr: "Bravo !"})
```

Let a player choose a block, then give it:

```text
if panel.choose_block({title: "Pick a block", body: {en: "Which block do you want?"}}, ["stone", "dirt", "grass"]):
    player.give(player.chosen(), 16)
```

Open the gate after the right answer, with a big panel:

```text
if panel.input({title: "The gate", body: {en: "Type the word of the forest."}, submit: "Open"}, "oak"):
    block.destroy([0, 64, 0], [0, 67, 0]);
    panel.big("The gate is open", {en: "A path leads north through the trees.\nTake the key to the right."}, "Go")
```

Spawn a creature when the player carries a key:

```text
if player.holds("diamond", "Alex") and block.is(5, 64, 5, "stone"):
    mob.spawn("zombie", [5, 65, 5]); panel.small("Something wakes...", 4)
```

## Sets City: sorting blocks into sets

The first map of the math game, **Sets City** (`assets/content/world.plan.json`), is a walled city
with a storage depot, two garages and a plaza floor drawn as two overlapping square rings: the
wood ring and the stone ring of blocks that belong to both sets. Storage holds two sets of
blocks, 6 oak planks and 6 stone blocks. Garage A is the set of wood and Garage B is the set of
stone. The mission asks the player to move every block to its garage; the game gives a wooden
pickaxe at the start, and the storage blocks and the garage slots are marked with the access
marks of practice mode. Its five rules show the mission with `panel.big` and a small hint step
with `panel.small`: the brief and the pickaxe, the pickaxe back when it is lost, a warning for
a block in the wrong garage, a step hint when the wood set is done, and the completion panel
with the intersection explanation. `blocks.count` checks the sets:

```text
if blocks.count(-20, 65, -8, -18, 65, -7, "oak_planks") == 0
    and blocks.count(-20, 65, -4, -18, 65, -3, "stone") == 0
    and blocks.count(12, 65, -14, 21, 65, -7, "oak_planks") == 6
    and blocks.count(12, 65, -14, 21, 65, -7, "cobblestone") == 0
    and blocks.count(12, 65, 6, 21, 65, 13, "cobblestone") == 6
    and blocks.count(12, 65, 6, 21, 65, 13, "oak_planks") == 0:
    panel.big("Mission 1 complete!", "Garage A holds the set of wood and Garage B the set of stone.", "Continue")
```

A wrong block in a garage shows a small warning panel, with a condition on
`blocks.count(...) > 0`. A block put on a block marked with the Put Access Tool can be broken
again even after the break mark of its cell was used up, so a wrong block is never stuck. The
checkpoint of the rules is kept in the world (`places.ron`): a rule that already fired does not
run its actions again when the world is loaded, until its condition turns false and true again.
Edit the map with the world plan tools ([world-mcp.md](world-mcp.md)) or change
`tools/worldgen/sets_city.py` and run it again.

## How the game runs Rasa

- `rasa::parse(source)` reads a rule into a `Program`: the condition and its actions.
- `Program::check(host)` evaluates the condition in query mode; calls go to `Host::query`.
- `Program::run_actions(host)` evaluates the actions; calls go to `Host::action`, while
  calls inside the arguments of an action still ask queries.
- Every call receives a `site`: a number that counts the calls of the check or of the run in
  order. The game uses it to remember, for each rule and each panel call, the open panel and
  its answer.
- `Rule` is the saved form of a rule: `id`, `name`, `source`, `enabled`. `sanitize_rules`
  trims names and sources, gives an id to a rule without one and keeps at most 256 rules.
- The game's side of the calls is [`crates/client/src/solo/rules.rs`](../../crates/client/src/solo/rules.rs):
  it implements `rasa::Host`, runs the rules each second and sends the panels to the clients.
  The panels themselves are drawn by
  [`crates/client/src/ui/hud/rule_panels.rs`](../../crates/client/src/ui/hud/rule_panels.rs)
  and the editor by
  [`crates/client/src/ui/hud/rulebook.rs`](../../crates/client/src/ui/hud/rulebook.rs).

### Inside the crate

| File | Part |
|------|------|
| `crates/rasa/src/lexer.rs` | Splits the source into tokens with their character positions. |
| `crates/rasa/src/parser.rs` | Reads tokens into the expression tree (`ast.rs`) of one rule. |
| `crates/rasa/src/ast.rs` | `Program`, `Expr`, operators. |
| `crates/rasa/src/runtime.rs` | `Host` and the evaluator: operators, pure methods, calls to the host. |
| `crates/rasa/src/value.rs` | `Value`: bool, number, text, list, map, and conversions. |
| `crates/rasa/src/rule.rs` | `Rule`, `sanitize_rules` and the limits. |
| `crates/rasa/src/error.rs` | `ParseError` (with a character position) and `RuntimeError`. |
| `crates/rasa/src/lib.rs` | The public API and the documentation of the crate. |

### Extending Rasa

- **A new value method** that needs nothing of the game: add its name to `PURE_METHODS` and a
  branch to `pure_method` in `runtime.rs`, and add a test there.
- **A new game query or action**: add a namespace and name to the tables above, handle it in
  `RuleHost::query` or `RuleHost::action` in `crates/client/src/solo/rules.rs`, and add the
  documentation here. The crate itself does not change: it passes every qualified call to the
  host. A new panel kind also needs a variant in `RulePanelKind`
  (`crates/shared/src/world/rulebook.rs`), the drawing in `rule_panels.rs`, and the answer
  check in `RuleEngine::respond`.
- **A new syntax form**: change `lexer.rs`, `parser.rs` and `ast.rs`, give it a meaning in
  `runtime.rs`, and run both `cargo test -p rasa` and the game tests that cover the rules.

## Messages

The rulebook travels in the protocol: `SaveRules` sends the edited list from the client to the
server, `OpenRules` sends the rules to the editor, `ShowRulePanel` opens a panel on the
clients, `RespondRulePanel` sends a player's answer back and `CloseRulePanel` closes a panel.
