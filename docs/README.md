# The documentation of rustcraft

One reader, one door. The pages are sorted by what you came to do, as in
[Diátaxis](https://diataxis.fr): play, learn by doing, get one task done, look something up,
or understand why it is so.

## Play

For players. The wiki and the game's Codex (F1) say the same.

- [What is in the game](./play/features.md)
- [Install the game](./play/install.md): the archives, the nightly
- [Play on an iPhone or an iPad](./play/iphone.md): the app signed with your Apple ID, or the page in Safari
- [Controls](./play/controls.md)
- [Saves and settings](./play/saves.md): the game folder
- [Command-line options of the game](./play/command-line.md)
- [Claude](./play/claude.md): the agent that builds beside you

## Tutorials: learn by doing

- [Build the game](./tutorials/first-build.md): `just install` on each platform,
  `just play`, and how to keep the builds short

## How-to guides: one task, one page

- [Add a block](./how-to/add-a-block.md), its texture and its recipe, without recompiling
- [Run the tests](./how-to/run-the-tests.md): the levels, a loaded machine, main stays green
- [Write an end-to-end test](./how-to/write-an-e2e-test.md)
- [Update the golden screenshots](./how-to/update-goldens.md)
- [Hot-patch the client](./how-to/hot-reload.md) (`just hot`)
- [Drive the game headless](./how-to/brp.md) with the Bevy Remote Protocol (`just brp`)
- [Cut a release](./how-to/cut-a-release.md): the channels, the stable release, the nightly

## Reference: exact, and in part generated

- [ARCHITECTURE.md](../ARCHITECTURE.md): the map of the code, and where to look; the details in
  [reference/architecture/](./reference/architecture/)
- [The content format](./reference/content-format.md): every field of the blocks, items,
  recipes, families and mobs
- [The network protocol](./reference/protocol.md), generated from `crates/protocol/changes/`
- [Where the assets come from](./ASSETS.md), and [ressources.txt](./ressources.txt)
- [The hub](../apps/hub/README.md): accounts, realms, the official network, its deployment
- [The changelog fragments](../changelog.d/README.md) and
  [the protocol changes](../crates/protocol/changes/README.md)

## Decisions and proposals

- [adr/](./adr/README.md): the decisions taken, numbered, one page each
- [rfcs/](./rfcs/): the proposals and designs
- [releases/](./releases/README.md): the notes of each version, generated at the release

## Contributing

[CONTRIBUTING.md](../CONTRIBUTING.md) has the checks, the commits and the branches;
[AGENTS.md](../AGENTS.md) the rules the coding agents follow, which also say what a change
rebuilds and how to write a test; [SECURITY.md](../SECURITY.md) how to report a vulnerability.
