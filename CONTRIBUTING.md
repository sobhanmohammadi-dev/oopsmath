# Contributing

This repository is the single-player fork of rustcraft maintained at
[sobhanmohammadi-dev/oopsmath](https://github.com/sobhanmohammadi-dev/oopsmath).

Everything in the repository is in English: code, comments, commits and changelog fragments.

- How to build and run the game: [Build the game](./docs/tutorials/first-build.md).
- All documentation: [docs/README.md](./docs/README.md).
- Code map and invariants: [ARCHITECTURE.md](./ARCHITECTURE.md).
- Rules for coding agents, rebuild behavior and test guidelines: [AGENTS.md](./AGENTS.md).

## Checks

Run focused checks while working:

```sh
cargo fmt --check
cargo test -p shared --lib <filter>
cargo test -p client --lib -- <filter>
just check-content        # after changing assets/content/**/*.ron
```

`just check` runs formatting, clippy and the test suite. The full client test suite can be heavy;
run the smallest test that covers your change first.

## Tests

- While working, run the tests of what you change with `cargo test -p <crate> --lib -- <filter>`.
- `just test-fast` runs unit tests without the end-to-end client tests.
- `just test-smoke` runs the smoke end-to-end tests.
- `just test` runs every test.

A test should catch a bug, not freeze today's content. Prefer properties and data-driven
assertions over exact counts or copied English text. See "Writing tests" in
[AGENTS.md](./AGENTS.md#writing-tests).

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):

```
<type>[optional scope]: <description>
```

Allowed types include `feat`, `fix`, `perf`, `docs`, `style`, `refactor`, `test` and `build`.
Write commit messages in the present tense, for example `add world template docs`.

## Changelog and protocol

A change players can see adds one file to [`changelog.d/`](./changelog.d/README.md): a short
header (`kind`, `area`) and the player-facing text. `just xtask changelog` checks fragments.
Do not edit `CHANGELOG.md` or `docs/releases/` by hand.

A change to the network protocol adds one file to
[`crates/protocol/changes/`](./crates/protocol/changes/README.md). The build counts those files
into the protocol number and hashes their names. Never write a protocol number by hand. For a
feature branch, leave `docs/reference/protocol.md` out unless you are cutting a release.

Generated reference pages (`docs/reference/cli.md` and `docs/reference/commands.md`) are written
by `just docs`. Run it after changing command-line options or chat commands and commit the result.

## Branches and dependencies

- Keep `main` building and free of warnings.
- Use lowercase branch names such as `new-contents`.
- Workspace dependency versions live in the root `Cargo.toml`; a crate takes them with
  `workspace = true`. A `Cargo.lock` or feature change rebuilds Bevy and every dependency, so
  keep it separate from other changes.
