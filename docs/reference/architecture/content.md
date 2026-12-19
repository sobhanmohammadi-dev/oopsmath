# The content registry

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

## The content registry

The properties of the blocks, the items, the recipes, the smelting, the fuels, the families of
items and the mobs are data, `assets/content/rustcraft/*.ron`, read into one table, `Content`
(`crates/shared/src/content/`: `files.rs` reads the files, `blocks.rs`, `items.rs`, `recipes.rs`,
`families.rs`, `mobs.rs` and `look.rs` hold what they define). [content-format.md](../content-format.md) documents the
files, and `docs/rfcs/content-registry.md` the design.

- **The table of the process**: `content()` reads it, and the getters of `BlockId`, `ItemId`
  and `MobKind` read it in turn, on any thread. It is a snapshot never changed in place:
  `install` puts a new one in its stead and leaks the old one, so that a reference taken from
  `content()` stays valid for the whole process; `install_changed` and the placeholders
  (`hold_block_place`) change a clone under the same lock. `Content::generation` is 0 for the
  content the process starts with and one more at each install. The game reads the files at start (`content::start`, from `<assets>/content/rustcraft/`, else
  the source tree's), and stop on an error; a process that did not, the tests, starts on those
  of the source tree. `--check-content` (`just check-content`) reads them without a game.
- **The server** (`crates/client/src/solo/content.rs`): `ContentFiles` reads the files again when
  `GameServerConfig::content` says so (`ContentSource`: the tests keep the content they started
  with; solo watches the files). A `notify` watcher on the folder above
  the files, `content/`, which holds every namespace, asks for a read 200 ms after the last save
  of a `.ron` file, and `/reload`, an operator's command, asks for one at once;
  `reload_content_system` reads them after the messages of the tick. A reload keeps the numbers
  of the content it replaces: a new name takes the next number, and a name the files no longer
  define keeps its number as a placeholder. Valid files are installed if they change something,
  then sent to every player; an error changes nothing, and goes to the log and to the chat of
  the operators alone. A solo world opened on files that broke while the game ran keeps the
  content of the process, and tells why to its player once joined.
- **The `Content` message** (`ServerToClientMessage::Content`): the server sends the whole
  table to a player who joins, after its `AuthRegisterResponse` (to every player, if the file of
  the one who joins gave the content placeholders), and to every player after each reload.
- **The join check**: a client plays only with content that is whole and whose blocks and items
  of the engine are the first of the table, by the same names as its own
  (`Content::engine_mismatch`); otherwise the session ends with the reason (`Dismissal`).
- **The client** (`crates/client/src/world/content.rs`): `apply_received_content_system` applies the
  content received. The client of a solo world installs nothing: its server shares the content
  of the process and alone writes it. The client of a remote server installs what it was sent,
  once no embedded server of an earlier session still runs (one may still be saving its world,
  and reads the content of the process). `AppliedContent` is the content the chunks on display
  and the caches were last made for: when the received one draws otherwise
  (`Content::draws_like`), the textures are built again and every chunk is meshed again.
  `ContentGeneration` is the generation applied last, which the caches watch
  (`resource_changed`): the new textures, the dropped items, the minimap and the item browser.
