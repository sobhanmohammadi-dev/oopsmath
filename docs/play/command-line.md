# Command-line options of the game

The game prints its options with `--help` and its version with `--version`. Under `cargo run`,
options go after `--`:

```sh
cargo run -p rustcraft-game --bin client -- --world-builder
```

`just play` passes its arguments to the game, so these work too:

```sh
just play --world-builder
just play --player-name PlayerOne
```

## Options

`rustcraft [OPTIONS]`

| Option | Description |
|--------|-------------|
| `-g`, `--game-folder-path <path>` | The game folder to use instead of the default one. `just play` uses `.run/client-1` inside the repository. |
| `-a`, `--assets-folder-path <path>` | The folder textures and assets are read from. `just play` uses the repository's `assets/` folder. In a release, the default is the `data` folder beside the binary. |
| `-p`, `--player-name <name>` | Plays under this name for one run. |
| `--touch` | Uses the touch controls at once and keeps them, even after a key or a click. |
| `--world-builder [<world>]` | Launches the Creative world builder. Without a value, it opens an empty Void world with a single block under the player. With a file (`--world-builder world.ron` or `--world-builder world.plan.json`), it loads that world, template RON or world plan JSON into the builder with its blocks, dummies, access marks and rules. Press `Ctrl+S` to export the world as `world-builder.ron` in the game folder. |
| `--use-custom-textures` | Reads block and item textures from `graphics/custom_textures/` of the assets folder instead of `graphics/base_textures/`. |

The game also reads the `RUST_LOG` environment variable to choose what it logs, for example
`RUST_LOG=client=debug,warn`.

The generated reference is in [the command-line reference](../reference/cli.md).
