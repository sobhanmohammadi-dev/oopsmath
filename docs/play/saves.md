# Saves and settings

## Worlds

Each world has its own folder under `saves/`:

- `world.ron`: metadata (name, seed, time, mobs, game mode, difficulty and other world state).
- `chunks/`: one file per region of 8×8×8 chunks.
- `containers/` and `furnaces/`: what chests and furnaces hold.
- `players/`: player position and inventory.
- `places.ron`: signs, bedrolls, dummies, the block access marks of practice mode
  (`breakable` and `placeable`) and the Rasa rules of the rulebook (`rules`), with other
  per-position data.

The game saves every 60 seconds, when a player leaves and when the game is closed. "Save now" in
the game menu saves at once. Closing the window in a world saves it first. Worlds saved by older
versions are converted on first load.

The Singleplayer screen writes `world.ron` when it creates a world, renames the folder and the
name in `world.ron` when it renames a world, and deletes the folder after asking when it deletes
a world.

## World templates

You can make every new world start from a static template built in the world builder.

1. Run the game with `--world-builder` (`just play --world-builder`):
   ```sh
   just play --world-builder
   ```
   The game opens a fresh, empty Void world in Creative mode. To load an existing world,
   template or world plan back into the builder, give its file after the option:
   ```sh
   just play --world-builder world.ron
   just play --world-builder world.plan.json
   ```
   A relative path is read from the folder the game was started in. The world opens in Creative
   with its blocks, dummies, access marks, barriers, signs and rules, ready to change and export
   again. The world-builder world under `saves/world-builder` is replaced by what was loaded.
2. Build the world and press `Ctrl+S`. The game writes `world-builder.ron` in your game folder.
   It holds everything the world has: the chunks, the names of the content of their blocks and
   items, the dummies with their skins, animations and texts, the Break Access and Put Access
   marks, the rulebook, the signs and the other places.
3. Copy `world-builder.ron` into the assets folder at one of these paths, or write a world
   plan JSON (`world.plan.json`, see [World MCP and AI tools](../reference/world-mcp.md)). In
   the **New world** screen you can also type a plan file in **World plan file (optional)** to
   load a world an AI built, without putting it in the assets folder. The
   game checks the folders `assets/content/`, `assets/content/rustcraft/` and `assets/` in
   that order, and in each folder looks for `world.plan.json`, then `world.ron`, then
   `world-builder.ron`, and uses the first file it finds. The game's own first map,
   **Sets City** (`assets/content/world.plan.json`), is the default template:
   - `assets/content/world.plan.json`
   - `assets/content/world.ron`
   - `assets/content/world-builder.ron`
   - `assets/content/rustcraft/world.plan.json`
   - `assets/content/rustcraft/world.ron`
   - `assets/content/rustcraft/world-builder.ron`
   - `assets/world.plan.json`
   - `assets/world.ron`
   - `assets/world-builder.ron`

   In a release, the assets folder is `data/` beside `bin/rustcraft`.
4. In the game, create a new world. The game reads the template and copies its chunks,
   metadata and places (`places.ron`) into the new world instead of starting from the normal
   generated world. The template's Creative mode is changed to Practice, the mode of a world
   built for others to play: no health nor hunger, no attacks on creatures, and only the blocks
   marked with the Break Access Tool break and only those marked with the Put Access Tool take
   a new block. The world builder itself stays Creative.

Both the single-file `WorldData` exported by the world builder, a `world.ron` `WorldMeta`
template and a world plan JSON can be read. A template exported before templates carried `block_names` is completed
with the names of the current content, so its blocks no longer load as the `Debug` block (the
block of the letters F, L, T); export it again to keep the names in the file. If a template
file is found but cannot be parsed, the game reports an error and does not create the world.
Without a template file, new worlds use the normal generated world.

## The first map: Sets City

The default template is **Sets City**, a walled city played in Practice mode with a 23-stage
set-theory course written in Rasa. The city has a ring road, a plaza with a fountain, market
stalls, houses, lamps and trees; the land outside runs 360 blocks past the wall with grass,
hills, ponds and forest, and barrier blocks close the gates so the player cannot leave the
land and see the Void. In the academy at the middle, 5 by 5 rooms are joined by doors of
barrier blocks. The player starts in Mission 1 with a wooden pickaxe from the first rule, and
each room's exit door opens only when its mission is complete: 6 stages introduce sets (order,
duplicates, rearranging and well-defined rules), 3 teach membership with ∈ and ∉ and a gate
that checks carried blocks, 4 teach subsets with ⊆, 3 teach intersection with ∩, 4 teach union
with ∪ and a warning against duplicate elements, and 3 teach difference with Alex's and
Emily's farms. Dummies, large panels, small hints and the painted floor show each task; a
completed stage opens its door and explains the concept. The rules are in
[Rasa](../reference/rasa.md#sets-city-the-academy-of-sets).

## Practice mode

A world made from a template is played in Practice mode: there are no hearts and no hunger,
creatures cannot be attacked (the sword, the bow and the other weapons do nothing), and the
player can break only the blocks marked with the **Break Access Tool** and put blocks only on
the blocks marked with the **Put Access Tool**. Both tools are in Creative and in the world
builder: hold one and right click a block to mark or unmark it. The marks are drawn as boxes
while you hold an access tool, and as a tint at all times: breakable blocks have a red tint,
placeable cells a green tint. The blocks of the world around a marked cell, such as the floor
under a green tray, stay protected: only a block a player put on a placeable cell can be broken
again from any face, even after the break mark of that cell was used, so a wrong block never
gets stuck and the tray or the wall beside it cannot be broken by accident. Breaking in
Practice mode takes one hit and gives the block at once. A block of the world only loses its
marks when an access tool changes them, not when the block is broken. Training dummies turn to
face the local player, and their boards show the icons of blocks named in their texts.

## Rulebook

Hold the **Rulebook** and right click to open the editor: add a rule, edit or delete one. A
rule is written in Rasa, for example
`if block.getid(62, 82, 12).lowers() == "grass": block.destroy([0, 0, 10], [0, 0, 0])`. Rules can
put and destroy blocks, spawn dummies and creatures, give items and show small or large panels
to the players. The full language is in [the Rasa reference](../reference/rasa.md).

The game saves a checkpoint of the rules with the world (`places.ron`): a rule that already
fired and stays true does not run its actions again when you leave and come back to the world.
The checkpoint is cleared when the rules are saved in the rulebook and when a template is
exported.

## Languages

The game speaks English, French, Portuguese (Brazil), Persian and Arabic. Settings → Interface →
Language chooses one, and a new game starts in the language of the system when it is one of
these. Every language file has every key; a text not translated yet stays in English in Persian
and Arabic for now. Persian and Arabic use the Vazirmatn font of `assets/fonts/` for the
Arabic script.

## Barrier

The **Barrier** is an invisible block that stops players and creatures. It shows as a box only
while you hold a barrier block in hand.

`assets/content/rustcraft/` also holds the game's content `.ron` files (`blocks.ron`, items,
recipes and so on). A world template named `world.ron` or `world-builder.ron` there is read as a
template, not as content.

## Settings

Settings are saved as soon as they change in the game folder:

- `keybindings.ron`
- `audio.ron`
- `interface.ron` (UI scale, inventory tweaks)
- `view.ron` (mouse sensitivity, field of view, fullscreen)
- `video.ron` (render distance, clouds, shaders and other video settings)
- `item_browser.ron` (item browser bookmarks)

## Player

In a world you are one player whatever name you show: the world keeps your position and
inventory under the same id (`players/<id>.ron`). `--player-name <name>` plays under another
name for one run.

## The game folder

The game folder holds saves, settings and exported templates. By default it is
`$XDG_DATA_HOME/rustcraft` (`~/.local/share/rustcraft`) on Linux, `%APPDATA%\rustcraft` on
Windows and `~/Library/Application Support/rustcraft` on macOS.

In this fork, `just play` uses `.run/client-1` inside the repository as its game folder. Pass
`--game-folder-path <path>` to use another one ([Command-line options](./command-line.md)).
