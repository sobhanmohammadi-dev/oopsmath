# Documentation

Documentation for this single-player fork of rustcraft. The pages are grouped by what you want
to do.

## Play

- [What is in the game](./play/features.md)
- [Install the game](./play/install.md)
- [Controls](./play/controls.md)
- [Saves and settings](./play/saves.md): includes world-template placement
- [Command-line options](./play/command-line.md)
- [Claude](./play/claude.md)

## Tutorials

- [Build the game](./tutorials/first-build.md): `just install`, `just play` and fast rebuilds

## How-to guides

- [Add a block](./how-to/add-a-block.md): a block, its texture and its recipe without recompiling
- [Run the tests](./how-to/run-the-tests.md)
- [Write an end-to-end test](./how-to/write-an-e2e-test.md)
- [Update the golden screenshots](./how-to/update-goldens.md)
- [Hot-patch the client](./how-to/hot-reload.md) (`just hot`)
- [Drive the game headless](./how-to/brp.md) with the Bevy Remote Protocol (`just brp`)
- [Cut a release](./how-to/cut-a-release.md)

## Reference

- [ARCHITECTURE.md](../ARCHITECTURE.md): the map of the code
- [The content format](./reference/content-format.md): fields of blocks, items, recipes and mobs
- [Rasa, the rulebook language](./reference/rasa.md): syntax, queries, actions, panels and Sets City
- [World MCP and AI tools](./reference/world-mcp.md): world plans, the `world-mcp` server and tools
- [The network protocol](./reference/protocol.md), generated from `crates/protocol/changes/`
- [Where the assets come from](./ASSETS.md)
- [The changelog fragments](../changelog.d/README.md) and
  [the protocol changes](../crates/protocol/changes/README.md)

## Contributing

[CONTRIBUTING.md](../CONTRIBUTING.md) covers checks, tests and commits.
[AGENTS.md](../AGENTS.md) covers the rules for coding agents.
[SECURITY.md](../SECURITY.md) explains how to report a vulnerability.

Older design notes in `adr/`, `rfcs/` and `releases/` are kept for history. Some of them still
describe the upstream multiplayer service, hub and release network; they are not part of this
single-player fork.
