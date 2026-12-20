# Saves and settings

## Worlds

Each world has its own folder under `saves/`:

- `world.ron`: metadata (name, seed, time, mobs, game mode, difficulty and other world state).
- `chunks/`: one file per region of 8×8×8 chunks.
- `containers/` and `furnaces/`: what chests and furnaces hold.
- `players/`: player position and inventory.
- `places.ron`: signs, bedrolls, displays and other per-position data.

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
   The game opens a fresh, empty Void world in Creative mode.
2. Build the world and press `Ctrl+S`. The game writes `world-builder.ron` in your game folder.
3. Copy `world-builder.ron` into the assets folder at one of these paths. The game checks them
   in this order and uses the first file it finds:
   - `assets/content/world.ron`
   - `assets/content/world-builder.ron`
   - `assets/content/rustcraft/world.ron`
   - `assets/content/rustcraft/world-builder.ron`
   - `assets/world.ron`
   - `assets/world-builder.ron`

   In a release, the assets folder is `data/` beside `bin/rustcraft`.
4. In the game, create a new world. The game reads the template and copies its chunks and
   metadata into the new world instead of starting from the normal generated world. The template's
   Creative mode is changed to Survival so normal worlds still start in Survival.

Both the single-file `WorldData` exported by the world builder and a `world.ron` `WorldMeta`
template can be read. If a template file is found but cannot be parsed, the game reports an
error and does not create the world. Without a template file, new worlds use the normal generated
world.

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
