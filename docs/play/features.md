# What is in the game

This single-player fork of rustcraft is a voxel sandbox with survival, Creative mode, Practice
mode, the world builder, static world templates and a rulebook written in Rasa.

## The world

- Procedural worlds generated from a seed: plains, forests, taigas, jungles, savannas, deserts,
  mountains, snowy lands, rivers and oceans.
- Caves, ores, villages, dungeons, ruins and other structures.
- Day and night, weather, rain, snow and thunderstorms.
- A round world option, multiple world presets and world-generation settings.

## Surviving

- Survival, Creative, Adventure, Spectator and Practice modes, with four difficulties.
- Practice mode for built worlds: no hearts, no hunger, no attacks on creatures; breaking and
  placing use the blocks marked with the Break Access Tool and the Put Access Tool.
- Health, hunger, air, falls, fire and lava; food to cook and farm; status effects from food,
  potions and creatures.
- Combat with swords, axes, spears, bows and crossbows, shields, dodges and armour.
- Animals to tame, breed and ride, plus hostile creatures, villagers, guardians and bosses.
- Farming and fishing.

## Making things

- Crafting at the table and in the inventory, smelting in the furnace, alchemy at the alembic,
  enchanting at the engraving table and repairs at the anvil.
- An item browser beside the open inventory: every item, its recipes and its uses, missing
  ingredients, and a button that fills the crafting grid.
- Tools in tiers, from wood to diamond and beyond, and ores that need the right pickaxe.
- Accessories, spells, electricity, vehicles, rails, trains and rockets.
- Building tools in Creative, including `/fill`, `/copy`, `/paste` and blueprints.
- The world builder and static world templates: build in an empty Creative Void world (or load
  a world or plan back with `--world-builder world.ron` or `--world-builder world.plan.json`),
  press `Ctrl+S` to export `world-builder.ron` with the blocks, dummies, access marks and
  rules, then place that file in the assets folder so new worlds start from it in Practice mode.
- A world plan JSON and the `world-mcp` MCP server and command-line tool for building worlds
  with an AI ([World MCP and AI tools](../reference/world-mcp.md)).
- The first map of the math game, **Sets City**: a walled city closed by hidden barriers,
  with a complete landscape of hills, ponds and forest past its wall, and an academy of 23
  set-theory missions in Rasa with texts in five languages. The missions teach sets and their
  properties, membership (∈ and ∉), subsets (⊆), intersection (∩), union (∪) and difference
  through practical puzzles with dummies, gates, large panels and sealed rooms; a stage opens
  the door to the next one and must be completed in order.
- A configurable dummy block: a figure with a skin, an animation and a text in each language;
  training dummies turn to face the player.
- Practice-mode access marks with a red tint on breakable blocks and a green tint on placeable
  cells, blocks put on them breakable again, and rule checkpoints saved with the world.
- English, French, Portuguese (Brazil), Persian and Arabic texts, with the Vazirmatn font for
  the Arabic script.
- The Rulebook and Rasa: rules that destroy or put blocks, spawn dummies and creatures, give
  items, and show small hints or large panels with text, a scrollable page, an answer to type or
  a chooser of the blocks of the game.
- The invisible Barrier block, seen only while holding a barrier block.

## Around the game

- Keys you can change in Settings, touch controls, skins to choose or import, a world map and a
  minimap, sounds and music.
- The Journal: the world map. Claude integration for building and playing beside you in a
  world ([Claude](./claude.md)).
