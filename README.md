# rustcraft — single-player fork

A single-player voxel sandbox with a world builder and static world templates.
This fork is maintained at [sobhanmohammadi-dev/oopsmath](https://github.com/sobhanmohammadi-dev/oopsmath)
from the open-source rustcraft codebase. It is built in Rust with
[Bevy](https://bevy.org).

![A bay between conifers and autumn woods, under a snowy peak](./docs/screenshots/terrain.webp)

The game includes procedural worlds with biomes, caves, villages and dungeons; survival with
hunger, tools, crafting, furnaces and mobs; the world builder; and Creative and Survival modes.
The feature list is in [what is in the game](./docs/play/features.md).

## Play

Download a build or run it from source with `just play`:

```sh
git clone https://github.com/sobhanmohammadi-dev/oopsmath
cd oopsmath
just install    # system packages, Rust and its toolchain
just play
```

The first build compiles Bevy and takes a while. Later builds are much faster. The build guide
([Build the game](./docs/tutorials/first-build.md)) explains the other recipes and how to keep
builds short.

## World builder and world templates

1. Start the world builder with:

   ```sh
   just play --world-builder
   ```

   It opens a fresh, empty Void world in Creative mode.
2. Build the world and press `Ctrl+S`. The game saves `world-builder.ron` in the game folder.
3. Copy that file into the game's assets folder, using one of these paths (the first match wins):

   - `assets/content/world.ron`
   - `assets/content/world-builder.ron`
   - `assets/content/rustcraft/world.ron`
   - `assets/content/rustcraft/world-builder.ron`
   - `assets/world.ron`
   - `assets/world-builder.ron`

   For an installed release, the assets folder is the `data/` folder beside `bin/rustcraft`.
4. Create a new world in the game. The game reads the template and copies its chunks and
   metadata into the new world. The template's Creative mode is changed to Survival so normal
   worlds still start as normal worlds. If no template is present, the game generates its usual
   world.

The current lookup order and behavior are in
[`crates/client/src/solo/world/template.rs`](./crates/client/src/solo/world/template.rs).

## Documentation

- [The documentation](./docs/README.md): all guides and references.
- [Controls](./docs/play/controls.md)
- [Saves and settings](./docs/play/saves.md)
- [Command-line options](./docs/play/command-line.md)
- [Add a block](./docs/how-to/add-a-block.md)
- [Build the game](./docs/tutorials/first-build.md)
- [ARCHITECTURE.md](./ARCHITECTURE.md): the code map
- [CONTRIBUTING.md](./CONTRIBUTING.md): checks, tests and commits
- [AGENTS.md](./AGENTS.md): rules for coding agents

Textures, sounds and fonts and their sources are listed in [docs/ASSETS.md](./docs/ASSETS.md).
