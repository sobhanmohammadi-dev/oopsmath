# Architecture

This is the map of the repository: where things are, and what must stay true. It says where to
look, not how each part works; that is in [docs/reference/architecture/](docs/reference/architecture/README.md),
one page per part, and in the doc comments of the files named there. Read this page before your
first change, and again when a change crosses a frontier named below.

## Bird's-eye view

rustcraft is a voxel sandbox: the game simulates the world and draws it with Bevy, with the
simulation running in [crates/client/src/solo/](crates/client/src/solo/). A separate service, the
hub, holds accounts, device certificates, hosted worlds and the official network; the game talks
to it over HTTPS and JSON.

What the world contains is mostly data: blocks, items, recipes, mobs and biomes are read from
`.ron` files at run time. Rust is for the engine.

## Code map

Each folder of the root holds one role ([ADR 0010](docs/adr/0010-the-repository-is-laid-out-by-role.md)):
`crates/` the crates of the game's workspace, `apps/` the products built apart from it, `ops/`
what goes to a machine and `vendor/` the crates of others we patch; then `assets/`, `games/`,
`tools/` and `docs/`.

### The root workspace

| Path | What it is |
|------|------------|
| `crates/shared/` | What the game and the hub share: network messages and their encoding, chunks and the block containers, the player simulation, worldgen, the content registry, the syntax of the chat commands. |
| `crates/client/` | The game window, as a library: menus and HUD (`ui/`), rendering (`world/rendering/`), inputs, audio, prediction, the solo simulation and world builder (`solo/`), end-to-end tests (`e2e/`). |
| `crates/game/` | The game's binary (`client`). The only crate that embeds the commit. |
| `crates/web/` | The game in a browser page (`apps/web/play/README.md`): the client alone, built for wasm32 (<code>shared::web_files</code>). |
| `crates/android/` | The Android library (`apps/android/README.md`), built with `tools/dev/android.sh`. |
| `crates/ios/` | The iOS application (`tools/dev/ios.sh`). |
| `crates/protocol/` | What the game and the hub share, with no Bevy: hub API types, identity, status packets, `DEFAULT_HUB`, and the protocol version counted from `changes/`. |
| `crates/rc_core/` | The base under `shared`, with no block, item, player or message in it: constants, folders, the files of a browser page, the clocks of the performance report, the markup of the texts. `shared` gives its modules again (`shared::paths`). |
| `crates/codex/` | The Codex, the in-game wiki: its markup, guides and tables. Read by the client only. |
| `crates/rc_audio/` | The sound engine: the mix, its voices, the table of the sounds and what plays them. The triggers that listen to the game are `crates/client/src/audio/`. |
| `crates/rc_perf/` | The performance report without the game it measures: the clocks of the frames and systems, the recorder, the words of the report, telemetry's batches. The client feeds it (`crates/client/src/perf_report/`). |
| `crates/rc_telemetry/` | The crash reports and the sending of telemetry: the player's agreement, each run's report, its watcher (`docs/reference/architecture/telemetry.md`). |
| `tools/xtask/` | `cargo xtask`: changelog, releases, generated reference pages, the layers of the crates, the size budget. Standard library only. |

### Workspaces of their own

| Path | What it is |
|------|------------|
| `apps/hub/` | The hub (axum, Postgres): accounts, realms, the official network, the web admin's API. Its own `Cargo.lock` and `target/`; see `apps/hub/README.md`. |
| `apps/launcher/` | The rustcraft launcher (egui), which installs and updates the game; see `apps/launcher/README.md`. |

### Everything else

| Path | What it is |
|------|------------|
| `assets/` | What the game reads at run time: `content/` (the `.ron` content of the base game and of each pack), `lang/`, `codex/`, `graphics/`, `sounds/`, `music/`, `fonts/`, `ui/`. A release puts it in `data/` beside `bin/`. |
| `games/` | The packs of the official network (lobby, bedwars, skyblock...), each a folder with its content. A release puts them in `data/network/`. |
| `tools/dev/` | Development scripts (`headless.sh`, `prepush.sh`, `test-hygiene.sh`...). `tools/assetgen/` draws assets (a uv project, `just assetgen`); `tools/bench-rim/` and `tools/perf-viewer/` measure. |
| `apps/web/` | `site/` (rustcraft.dev), `wiki/`, `admin/` (the hub's web admin), `play/` (the page of the browser game, `just web`). |
| `apps/android/` | The Gradle project that packs the game's Android library (`crates/android`) into an APK (`just android`). |
| `ops/` | Docker images, systemd units, the Caddy site, the Cloudflare notes, Linux desktop files. |
| `vendor/` | The crates of others we patch (`renetcode`), out of the workspace. |
| `docs/` | The documentation; `docs/reference/` is exact and partly generated (`cargo xtask docs`). |
| `changelog.d/` | One fragment per visible change, assembled at release by `cargo xtask release`. |

## One tick

The simulation ticks at 20 Hz; its loop turns every 4 ms so the transport never waits for a tick.
The systems of the tick are in `crates/client/src/solo/network/` and `crates/client/src/solo/world/`,
in the order given in [server-tick.md](docs/reference/architecture/server-tick.md).

## One client frame

`GameSet` (`crates/client/src/state.rs`) chains the in-game systems of a frame:

1. **UiMode**: is a dialog open, or is the player typing?
2. **Input**: camera, selected slot, view mode.
3. **Simulation**: block interactions and movement, predicted on the local player.
4. **Reconciliation**: the states received are applied; a mismatch replays the inputs not yet
   acknowledged.
5. **Camera**: placed on the player, through portals when its eye crosses one.
6. **Meshing** (`PostUpdate`): chunks meshed by groups on the async compute pool.

Details: [client-frame.md](docs/reference/architecture/client-frame.md); prediction and
reconciliation: [prediction.md](docs/reference/architecture/prediction.md); the UI:
[ui-widgets.md](docs/reference/architecture/ui-widgets.md).

## Invariants

These hold everywhere; a change that breaks one needs a decision, not a patch.

- **The simulation is authoritative.** The client predicts its own player only, and takes the
  simulated state when they differ. The simulation checks every request.
- **One simulation, two sides.** `crates/shared/src/players` gives the same result from the same
  input on both sides. Anything that feeds it (blocks, physics constants, game rules) must be
  known to both.
- **Solo goes through the same code paths.** Do not add a shortcut that skips the simulation or
  the network layer.
- **The protocol is versioned by files.** A change of a network message, or of an enum sent in
  one, adds a file to `crates/protocol/changes/`; the build counts them into `PROTOCOL_ID` and
  hashes them into `PROTOCOL_HASH`. Enums that travel are append only: their position is
  their encoding. See [protocol.md](docs/reference/protocol.md).
- **Content is data.** Blocks, items, recipes, smelting, tags, families and mobs are `.ron`
  files ([content-format.md](docs/reference/content-format.md)); `BlockId` and `ItemId` are
  numbers given by name at load, the process's own, and saves store names, never numbers.
- **Old saves load.** A world saved by an older version is converted when a newer one loads
  it; a format change adds a version and its conversion
  ([saves.md](docs/reference/architecture/saves.md)).

## Frontiers

The dependencies point one way; keeping them so keeps builds short. `cargo xtask layers` checks
it: each crate of the root workspace has a layer (`tools/xtask/src/layers.rs`) and depends only
on the layers under its own. A new crate is given one there.

- `shared`, `crates/rc_core` under it and `crates/protocol` sit under `client`: an edit there
  rebuilds `client` and `codex`. Keep them small, and group their edits.
- `crates/protocol` has no Bevy: the hub depends on it, and on nothing else of the game.
  No game crate depends on the hub.
- `tools/xtask` depends on nothing: it reads the sources and data as text, so that it builds
  in seconds and leaves `Cargo.lock` alone.

## Cross-cutting concerns

| Concern | Where |
|---------|-------|
| Network ports, transport, authentication | [network.md](docs/reference/architecture/network.md), `crates/shared/src/channels.rs`, `crates/client/src/solo/network/` |
| The hub as the game sees it | [hub.md](docs/reference/architecture/hub.md), `apps/hub/README.md` |
| The content registry | [content.md](docs/reference/architecture/content.md) |
| Paths of the repository and of an install | `crates/rc_core/src/paths.rs` |
| Performance reports and telemetry | `crates/rc_perf/`, `crates/rc_telemetry/`, `crates/client/src/perf_report/` |
| End-to-end tests | [tests-and-limits.md](docs/reference/architecture/tests-and-limits.md), [docs/how-to/write-an-e2e-test.md](docs/how-to/write-an-e2e-test.md) |
| Known limits | [tests-and-limits.md](docs/reference/architecture/tests-and-limits.md#known-limits) |

## Generated reference

These pages are written by `cargo xtask docs` from the code; never edit them by hand:

- [cli.md](docs/reference/cli.md): the command-line options of the game.
- [commands.md](docs/reference/commands.md): the chat commands, from `shared::commands::COMMANDS`.
- [protocol.md](docs/reference/protocol.md): the protocol version and its changes
  (`cargo xtask protocol`).

`cargo xtask size` lists the source files over 1 500 lines: candidates to split.
