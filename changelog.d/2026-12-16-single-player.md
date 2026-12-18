---
kind: feature
area: game
---
The game is single-player only: the Multiplayer, Replays and content menus, player accounts, friend lists and online servers are gone. Worlds are always created with the same fixed seed and only ask for a name. Crafting, equipment slots and the recipe browser are removed from the inventory, which keeps its storage and the catalog of Creative mode.

The dedicated server, the mod loader and the mod SDK are gone. Worlds can start from a static template saved with `rustcraft --world-builder`: it opens a fresh empty Void world in Creative with one block under the player, `Ctrl+S` writes `world-builder.ron` in the game folder, and placing that file in `assets/content/` (or `assets/content/world-builder.ron`) makes the New world screen copy its blocks and metadata into each new world.
