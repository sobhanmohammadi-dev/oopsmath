# Notes for coding agents

Everything in the repository is in English: code, comments, commits and changelog fragments.

This file is the source of rules for every coding agent. `CLAUDE.md` and `GEMINI.md` import it.

When rules differ, an `AGENTS.md` above the checkout wins over this file, and this file wins
over `README.md` and `CONTRIBUTING.md`.

## Where things are

- The root workspace: `crates/shared` (game logic and worldgen), `crates/client` (Bevy, game
  window and local simulation in `solo/`), `crates/game` (the game binary), `crates/codex` (the
  in-game Codex), `crates/protocol`, `crates/rc_core` (base under `shared`), `crates/rc_audio`,
  `crates/rc_perf`, `crates/rc_telemetry`. Run the game with `cargo run -p rustcraft-game`.
- Assets are in `assets/`. Content packs are `.ron` files under `assets/content/rustcraft/`.
- Asset generators are Python scripts in `tools/assetgen/` (a uv project: `just assetgen list`,
  `run <target>`, `check`). What each generator writes is recorded in
  `tools/assetgen/assetgen/manifest.toml`. See `docs/how-to/add-a-block.md`.
- Development scripts are in `tools/dev/`, recipes in `Justfile`, and the code map in
  `ARCHITECTURE.md`. Never `find /`.
- UI goldens are in `crates/client/tests/golden/`. `UPDATE_GOLDEN=1` rewrites the ones a test
  run touches. See `docs/how-to/update-goldens.md`.
- Performance reports are written under `<game folder>/perf-reports/`. Time a span with
  `shared::perf_scope!("client.name")`.

Some upstream folders (`apps/`, `games/`, `ops/`, `vendor/`) remain for history or optional
tooling. This fork's game is single-player and runs from the root workspace.

## Git

- The repository remote is `https://github.com/sobhanmohammadi-dev/oopsmath`.
- Commit messages follow Conventional Commits; the types are in `CONTRIBUTING.md`.
- Never add yourself as a co-author of a commit: no `Co-Authored-By` line and no line naming an
  agent or session.
- A change players can see adds a file to `changelog.d/` (`<date>-<slug>.md`: a header with
  `kind` and `area`, then player-facing text). Format is in `changelog.d/README.md`.
  `just xtask changelog` checks fragments. Never edit `CHANGELOG.md` or `docs/releases/`.
- A change of the network protocol adds a file to `crates/protocol/changes/` (a short
  kebab-case name and one paragraph describing the change). Never write a protocol number.
- `docs/reference/cli.md` and `commands.md` are generated from code: after changing
  command-line options or chat commands, run `just docs` and commit the pages with the change.

## Builds

What a change rebuilds:

- `assets/content/**/*.ron`: nothing; content is read at run time.
- `assets/lang/*.ron` and `assets/codex/guides/*.md`: nothing; read at run time.
- Client shaders and `assets/ui/theme.ron`: nothing in a dev build; embedded in a release.
- A crate of ours rebuilds itself and the crates that depend on it. `shared`, `crates/rc_core`
  or `crates/protocol` rebuilds `codex` and `client`.
- Dependencies are built once per `target/` and profile.

To keep rebuilds short:

- While iterating, use `cargo check -p <crate>` on the crate you edit.
- Group edits of `shared` and `protocol`.
- Leave `.cargo/config.toml` and profiles in `Cargo.toml` alone.
- Never `cargo clean`.

## Tests

- While iterating, run targeted tests: `cargo test -p <crate> --lib <filter>`.
- Run the tests of shared logic with `cargo test -p shared --lib <filter>`.
- Goldens only report by default; `GOLDEN=strict` fails on a difference and `UPDATE_GOLDEN=1`
  rewrites them. Do not add new goldens for routine changes.
- `tools/dev/test-hygiene.sh` rejects a diff that adds a golden, a screenshot assertion, a
  literal count of ten or more, or a literal text locator in `e2e/`.

## Writing tests

A test exists to catch a bug, not to describe today's game.

Before writing a test, answer two questions:

1. What bug does it catch? Say it in the test's name.
2. Would it fail tomorrow if someone added an item, mob, text, key, button or screen, or retuned
   a number, without any bug? If yes, rewrite it before committing.

Write tests of behavior:

- Test what a player can do, what the game accepts or refuses, what is saved and loaded back,
  and properties that stay true for all content (every language has the same keys, for example).
- Read expected values from the data, not from copied lists or counts.
- Compare relations, not tuned values.
- In end-to-end tests, find elements by role, `Name`, marker or lang key, never by literal
  English text.
- Check UI structure: element exists, is visible, lies inside the window and does not overlap
  neighbours (`h.assert_layout_sane()`).
- Test at the lowest level that catches the bug.

Never add a literal count or list of content, an exact text a player reads, or a test that passes
with a known defect. Do not add a sleep or machine-time measurement; count ticks and frames.

When your change breaks an existing test:

- If it caught a real bug, fix your code.
- If it froze a detail you changed, rewrite the test to read the data or check a property in the
  same commit.

## Content

Blocks, items, recipes, smelting, fuel, tags, families, aliases and mobs are data in
`assets/content/rustcraft/*.ron`. Adding or tuning one is an edit there, with no Rust and no
build. Run `just check-content` to name the file, key and reason for the first error. In a
running game `/reload` reads them again. Schema and examples are in
`docs/reference/content-format.md`.
