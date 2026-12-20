# Architecture

This is the map of this single-player fork. It shows where the code is and what must stay
true. Read this page before your first change.

## Bird's-eye view

This is a voxel sandbox built with Rust and Bevy. The game runs a local session: the
authoritative simulation runs in [`crates/client/src/solo/`](crates/client/src/solo/), and the
client talks to that local session through the same message path as before. There is no
official network, account hub or remote server required to play.

World content is mostly data: blocks, items, recipes, mobs and biomes are read from `.ron` files
at run time. Rust is for the engine.

## Code map

The root workspace members are listed in `Cargo.toml`.

| Path | What it is |
|------|------------|
| `crates/shared/` | Game logic shared by the client and the local session: messages and their encoding, chunks and block containers, player simulation, world generation, the content registry and command syntax. |
| `crates/client/` | The game window: menus and HUD (`ui/`), rendering (`world/rendering/`), input, audio, prediction, the solo simulation and world builder (`solo/`), and end-to-end tests (`e2e/`). |
| `crates/game/` | The game binary (`client`). |
| `crates/codex/` | The in-game Codex, its markup, guides and tables. Read by the client. |
| `crates/rc_core/` | The base under `shared`: constants, paths, clocks and text markup. |
| `crates/rc_audio/` | The sound engine. Triggers that listen to the game are in `crates/client/src/audio/`. |
| `crates/rc_perf/` | Performance timing and reports. |
| `crates/rc_telemetry/` | Crash reports and telemetry helpers (the game still runs offline). |
| `crates/protocol/` | Protocol metadata and hub API types. The game's protocol version is counted from `crates/protocol/changes/`. |
| `tools/xtask/` | `cargo xtask`: changelog, generated reference pages, crate layers and size checks. Standard library only. |
| `tools/assetgen/` | Python generators for textures, sounds, models, fonts and other assets. |
| `tools/dev/` | Development scripts. |
| `assets/` | Runtime data: `content/`, `lang/`, `codex/`, `graphics/`, `sounds/`, `music/`, `fonts/`, `ui/`. Releases put it in `data/` beside `bin/`. |
| `docs/` | Player docs, guides, reference pages and historical design notes. |
| `changelog.d/` | One fragment per player-visible change. |

Some folders from the upstream project (`apps/`, `games/`, `ops/`, `vendor/`) are still in the
tree for history or optional tooling. The single-player game builds and runs from the root
workspace above.

## One tick

The simulation ticks at 20 Hz in the local session. Real-time ticks apply inputs, moves and
block interactions. World ticks run mobs, items, timers, liquids, weather, saves and the rest of
the world at the world-tick rate. The systems and ordering are in
[`crates/client/src/solo/network/dispatcher.rs`](crates/client/src/solo/network/dispatcher.rs).

## One client frame

`GameSet` ([`crates/client/src/state.rs`](crates/client/src/state.rs)) chains the in-game
systems of a frame:

1. **UiMode**: checks whether a dialog is open or the player is typing.
2. **Input**: camera, selected slot and view mode.
3. **Simulation**: block interactions and movement, predicted on the local player.
4. **Reconciliation**: applies the states received and replays inputs not yet acknowledged.
5. **Camera**: placed on the player, through portals when its eye crosses one.
6. **Meshing** (`PostUpdate`): chunks meshed by groups on the async compute pool.

The UI widgets are in [`crates/client/src/ui/`](crates/client/src/ui/).

## Invariants

- **The local simulation is authoritative.** The client predicts its own player and takes the
  simulated state when they differ. The simulation checks every request.
- **One simulation, two sides.** `crates/shared/src/players` gives the same result from the same
  input on both sides. Anything that feeds it must be known to both.
- **Solo uses the same code path.** Do not add a shortcut that skips the simulation or message
  layer.
- **The protocol is versioned by files.** A change to a network message, or to an enum sent in
  one, adds a file to `crates/protocol/changes/`. Enums that travel are append-only. See
  [protocol.md](docs/reference/protocol.md).
- **Content is data.** Blocks, items, recipes, smelting, tags, families and mobs are `.ron`
  files. See [content-format.md](docs/reference/content-format.md).
- **Old saves load.** A world saved by an older version is converted when a newer one loads it.
  A format change adds a version and its conversion.

## Static world templates

The world builder exports `world-builder.ron`. New worlds look for a template in this order:

1. `assets/content/world.ron`
2. `assets/content/world-builder.ron`
3. `assets/content/rustcraft/world.ron`
4. `assets/content/rustcraft/world-builder.ron`
5. `assets/world.ron`
6. `assets/world-builder.ron`

See [`crates/client/src/solo/world/template.rs`](crates/client/src/solo/world/template.rs) for
template parsing, installation and tests.

## Generated reference

These pages are written by `cargo xtask docs` from code; do not edit them by hand:

- [cli.md](docs/reference/cli.md): command-line options.
- [commands.md](docs/reference/commands.md): chat commands.

`cargo xtask size` lists source files over 1,500 lines.
