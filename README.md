# rustcraft

A voxel sandbox with survival, an underworld to go down into, a world builder and mini-games.
Written in Rust with [Bevy](https://bevy.org).

[![Check](https://github.com/rustcraft-dev/rustcraft/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/rustcraft-dev/rustcraft/actions/workflows/check.yml)
[![Release](https://img.shields.io/github/v/release/rustcraft-dev/rustcraft)](https://github.com/rustcraft-dev/rustcraft/releases/latest)

![A bay between conifers and autumn woods, under a snowy peak](./docs/screenshots/terrain.webp)

Procedural worlds with biomes, villages, dungeons and caves; survival with hunger, tools, a
furnace, enchantments and hostile mobs; the Abyss, a shaft 400 blocks across down to a boss; the
world builder and its templates; and mini-games on the official network. The whole list:
[what is in the game](./docs/play/features.md).

## Play

Download the game for **Windows**, **Linux** or **macOS** from the
[Releases page](https://github.com/rustcraft-dev/rustcraft/releases). Extract it and run
`bin/rustcraft`; keep `data/` beside `bin/`.
[Install the game](./docs/play/install.md) has the details.

The player guide:

- [Controls](./docs/play/controls.md): every key, and how to change them.
- [Saves and settings](./docs/play/saves.md): where the worlds and the settings are kept.
- [Command-line options](./docs/play/command-line.md) of the game.
- [Claude](./docs/play/claude.md): the agent that builds beside you.

The same in the game: the Codex (F1). On the web: the wiki, in `apps/web/wiki/`.

## Build

Install git and [just](https://github.com/casey/just) (`brew install git just`, `sudo apt install git
just`, `winget install Git.Git` and `Casey.Just`...), then, on Linux, macOS or Windows:

```sh
git clone https://github.com/rustcraft-dev/rustcraft
cd rustcraft
just install    # the system packages, Rust and its toolchain
just play
```

The first build compiles Bevy and takes a while; the next ones take seconds to a minute. What
`just install` installs on each platform, the other recipes (`just client 2`, a release folder)
and how to keep the builds short: [Build the game](./docs/tutorials/first-build.md).

## Make things

- [Add a block](./docs/how-to/add-a-block.md), an item or a recipe without recompiling: content
  is data, in `assets/content/`.

## Contribute

- [CONTRIBUTING.md](./CONTRIBUTING.md): the checks, the tests, the commit messages and the
  branches.
- [ARCHITECTURE.md](./ARCHITECTURE.md): the map of the code, and where to look.
- [The documentation](./docs/README.md): every page, for players and contributors.
- [Issues](https://github.com/rustcraft-dev/rustcraft/issues): bugs, feedback from a game, ideas.
- [SECURITY.md](./SECURITY.md): how to report a vulnerability.

The textures, sounds and fonts and where they come from: [docs/ASSETS.md](./docs/ASSETS.md).
