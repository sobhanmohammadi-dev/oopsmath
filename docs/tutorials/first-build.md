# Build the game

This tutorial takes you from a fresh machine to the game running from source, then shows how to
keep later builds short. The first build compiles Bevy and the other dependencies, so it takes a
while; later builds recompile only what changed.

## Install git and just

| System | Command |
|---|---|
| Arch Linux | `sudo pacman -S git just` |
| Fedora | `sudo dnf install git just` |
| Ubuntu 24.04, Debian 13 and later | `sudo apt install git just` |
| macOS | `brew install git just` |
| Windows 10 and 11 | `winget install Git.Git`, `winget install Casey.Just`, then open a new terminal |

On Windows, keep the folder the Git installer proposes (`C:\Program Files\Git`): the recipes run
in the `sh` it brings.

Without a package of just, install git alone: `sh tools/dev/install.sh` replaces `just install`
and installs just too.

## Get the sources and tools

```sh
git clone https://github.com/sobhanmohammadi-dev/oopsmath
cd oopsmath
just install
```

`just install` (`tools/dev/install.sh`) installs what the game needs to build and run:

- system packages through pacman, apt or dnf, or Apple's Command Line Tools on macOS, or
  Microsoft's C++ Build Tools on Windows;
- [rustup](https://rustup.rs) and the toolchain pinned by `rust-toolchain.toml`, including the
  Cranelift backend.

Run it again at any time; it installs only what is missing. It does not install a GPU driver:
the game needs a Vulkan-capable GPU driver.

### cargo-gc (recommended)

[cargo-gc](https://github.com/leostera/cargo-gc)
(`cargo install cargo-gc --locked`) removes stale builds from `target/`. The repository scripts
use it through `tools/dev/cargo.sh` when it is installed.

## Play

```sh
just play
```

`just play` builds the game in the `play` profile and starts it with the game folder
`.run/client-1` and the repository's `assets/` folder. The first run is the long one; after an
edit, the next `just play` is much faster.

Useful recipes:

```sh
just play                    # release speed with fast rebuild
just play --world-builder              # open the world builder in a fresh Creative Void world
just play --world-builder world.ron    # load a saved world or template into the world builder
just play-release            # full release build, slow to rebuild
just client                  # debug build with debug logs
just client 2                # second client with its own game folder and name
```

## Build a release folder

```sh
just generate-release-folder         # release/: bin/rustcraft and data/
./release/bin/rustcraft
```

The folder is laid out as a release: `data/` beside `bin/`.

In a running game, `/reload` reads content files again.

## World templates

Start the world builder, build the world, and press `Ctrl+S`. The game writes
`world-builder.ron` into the game folder. Copy it to `assets/content/world-builder.ron` (or
`assets/content/world.ron`, or under `assets/content/rustcraft/`) and create a new world in the
game to start from it. See [Saves and settings](../play/saves.md#world-templates).

## Keep builds short

- **Change data when you can.** Blocks, items, recipes and mobs are `.ron` files in
  `assets/content/`, and texts are in `assets/lang/`. Editing them rebuilds nothing. Run
  `just check-content` and `/reload` in a running game.
- **Check, do not build.** `cargo check -p client` or `-p shared` is cheaper than a full build.
- **Test what you changed.** `cargo test -p client --lib -- <filter>` and
  `cargo test -p shared --lib <filter>` build only what they need.
- **Hot patching.** `just hot` patches the running client when a `.rs` file is saved.
- **Leave the toolchain alone.** Changing `.cargo/config.toml`, profiles or features rebuilds
  every dependency. Never `cargo clean`.

What each kind of change rebuilds is in "Builds" of [AGENTS.md](../../AGENTS.md#builds).
