# Install and run the game

This fork is built from source. It does not use the upstream launcher, account hub or official
network.

## Build and run from source

Install git, [just](https://github.com/casey/just) and the system build packages as described in
[Build the game](../tutorials/first-build.md), then:

```sh
git clone https://github.com/sobhanmohammadi-dev/oopsmath
cd oopsmath
just install
just play
```

`just play` builds the game in the `play` profile and starts it with a game folder under
`.run/client-1` and the repository's `assets/` folder.

## Start the world builder

```sh
just play --world-builder
```

The game opens a fresh, empty Void world in Creative mode. Press `Ctrl+S` to export
`world-builder.ron` into the game folder. To change an exported world or open a saved world in
the builder, name its file: `just play --world-builder world.ron`.

## Install a world template

Place the exported template at one of these paths inside the assets folder:

- `data/content/world.ron`
- `data/content/world-builder.ron`
- `data/content/rustcraft/world.ron`
- `data/content/rustcraft/world-builder.ron`
- `data/world.ron`
- `data/world-builder.ron`

(`data/` is the installed game's assets folder; in a source checkout it is `assets/`.)
The first match in that order is used when you create a new world in the game; the world is
played in Practice mode. See [Saves and settings](./saves.md#world-templates) for details, and
[Rasa](../reference/rasa.md) for the rules of the rulebook.

## Build a release folder

```sh
just generate-release-folder
./release/bin/rustcraft
```

The release folder has `bin/rustcraft` and `data/`. Keep `data/` beside `bin/`.

## Updating

The worlds and settings are stored in your game folder, outside the build or release folder
([Saves and settings](./saves.md)), so updating the code or extracting a new build keeps them.
