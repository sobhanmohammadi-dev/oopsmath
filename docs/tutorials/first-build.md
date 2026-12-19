# Build the game

This tutorial takes you from a fresh machine to the game running from its sources, then shows the
few commands that keep the next builds short. It takes a while the first time: Bevy and the other
dependencies are compiled once, from 15 minutes on a fast machine to more than an hour on a
small one. Every build after that recompiles only what changed.

## Install git and just

The one step that differs between systems: [just](https://github.com/casey/just) runs the commands
of this repository, and installs the rest.

| System | Command |
|---|---|
| Arch Linux | `sudo pacman -S git just` |
| Fedora | `sudo dnf install git just` |
| Ubuntu 24.04, Debian 13 and later | `sudo apt install git just` |
| macOS | `brew install git just` |
| Windows 10 and 11 | `winget install Git.Git`, `winget install Casey.Just`, then open a new terminal |

On Windows, keep the folder the installer of Git proposes (`C:\Program Files\Git`): the recipes run
in the `sh` it brings.

Without a package of just (Ubuntu 22.04, a Mac without Homebrew), install git alone: below, `sh
tools/dev/install.sh` takes the place of `just install`, and installs just too.

## Get the sources and the tools

```sh
git clone https://github.com/rustcraft-dev/rustcraft
cd rustcraft
just install
```

`just install` (`tools/dev/install.sh`) installs all that the game needs to build and run:

- the system packages, with pacman, apt or dnf: it shows the command, and `sudo` asks your password.
  On macOS, Apple's Command Line Tools: click Install in the window that opens. On Windows,
  Microsoft's C++ Build Tools (several GB): accept the administrator window;
- [rustup](https://rustup.rs), and the nightly toolchain that `rust-toolchain.toml` pins, with the
  Cranelift backend.

Run it again at any time: it installs only what is missing. The toolchain and the first build take
about 13 GB.

It does not install the driver of an NVIDIA card, which goes with the system: it warns when no card
has a Vulkan driver. Nor does it know the other distributions, the read-only ones (Silverblue,
Bazzite: run it in a `toolbox` or a `distrobox`) and Windows on ARM.

### cargo-gc (recommended to develop)

Without it, `target/` keeps every build it ever made (older `Cargo.lock`s, toolchains, flags) and
grows by tens of GiB a month. With [cargo-gc](https://github.com/leostera/cargo-gc) installed
(`cargo install cargo-gc --locked`), the recipes of the `Justfile` and the scripts remove the builds
no recent command used (`tools/dev/cargo.sh`).

## Play

```sh
just play
```

`just play` builds the game in the `play` profile, at release speed but quick to rebuild, and
starts it with a game folder of its own in `.run/`, so your
installed game and its worlds are left alone. The first run is the long one; after an edit of
the code, the next `just play` takes seconds to a minute.

The commands are recipes of [just](https://github.com/casey/just); `just --list` lists them all.

```sh
just play                    # the client at release speed, quick to rebuild: to play and test
just play-release            # the client as released, for the best frame rate: slow to rebuild

just client                  # the client in debug, with the debug logs of the game
just client 2                # a second client, with its own game folder and name

just profile=play client 2   # `client` in another profile: play or release
```

## Build a release folder

```sh
just generate-release-folder         # release/: bin/rustcraft and data/
./release/bin/rustcraft              # the client
```

The folder is laid out as the archives of a release are: `data/` beside `bin/`.

In a running game, `/reload` reads the content files again.

## Keep the builds short

- **Change data, not code, when you can.** Blocks, items, recipes and mobs are `.ron` files in
  `assets/content/`, and the texts are in `assets/lang/`: editing them rebuilds nothing.
  `just check-content` checks the content in a second, and `/reload` loads it into a running
  game ([Add a block](../how-to/add-a-block.md)).
- **Check, do not build, while you write.** `cargo check -p client` (or `-p shared`)
  on the crate you edit is 3 to 4 times cheaper than a build.
- **Test what you changed.** `cargo test -p client --lib -- <filter>`,
  `cargo test -p shared --lib <filter>` build only what they need; `just test-fast`
  runs everything but the end-to-end tests ([Run the tests](../how-to/run-the-tests.md)).
- **Hot patching.** `just hot` patches the running client at each save of a `.rs` file, with
  no restart ([Hot-patch the client](../how-to/hot-reload.md)).
- **Leave the toolchain alone.** The nightly toolchain, the Cranelift backend for our crates,
  `mold` and the features unified over the workspace are what make the rebuilds short: changing
  `.cargo/config.toml`, the profiles of `Cargo.toml` or the features rebuilds every dependency.
  Never `cargo clean`.
- **Install cargo-gc** (above), or `target/` grows by tens of GiB a month.

What each kind of change rebuilds, in detail, is in "Builds" of [AGENTS.md](../../AGENTS.md#builds).
