# Architecture reference

The detailed architecture of rustcraft, one page per part. The short map of the repository,
where to look first, is [ARCHITECTURE.md](../../../ARCHITECTURE.md) at the root.

rustcraft's root Cargo workspace holds `shared`, `client`, `game` and the crates of `crates/`,
each named in [crates.md](crates.md). The hub (`apps/hub/`) and the launcher (`apps/launcher/`)
are separate Cargo workspaces. These pages say what each crate holds, how the parts talk, and in
which order things happen. The details live in the doc comments of the files named here.

| Page | What it covers |
|------|----------------|
| [crates.md](crates.md) | Each crate, its role and its dependencies; what `shared` holds. |
| [content.md](content.md) | The content registry (`Content`, the `.ron` files, `/reload`). |
| [network.md](network.md) | Ports, netcode, the status requests, the authenticated transport, the messages. |
| [prediction.md](prediction.md) | The player simulation, prediction and reconciliation, portals, lag compensation. |
| [server-tick.md](server-tick.md) | One simulation tick: the loop, the systems in order, chunks, mobs, liquids. |
| [gameplay-combat.md](gameplay-combat.md) | Damage, death, armour, combat, effects, alchemy, hostile mobs, villagers, experience, enchantments, the anvil. |
| [gameplay-world.md](gameplay-world.md) | Lost items, mounts, companions, the farm, the depth tiers, the lair, dungeons, maps, seas, furniture, the signal, logistics, progress. |
| [client-frame.md](client-frame.md) | One client frame: `GameSet`, inputs, meshing, rendering, sky, sound. |
| [ui-widgets.md](ui-widgets.md) | The theme, the widgets, the screens and dialogs of the UI. |
| [saves.md](saves.md) | The folder of a world, its files and their formats. |
| [hub.md](hub.md) | The hub, its accounts, realms and the official network, seen from the game. |
| [tests-and-limits.md](tests-and-limits.md) | How the end-to-end tests run the real client, and the known limits. |
