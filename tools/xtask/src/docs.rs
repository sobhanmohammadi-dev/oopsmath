//! `cargo xtask docs`: the generated pages of `docs/reference/`.
//!
//! - `cli.md` is made here, from the text of the clap `Args` of the game: xtask depends on no
//!   crate of the game, so that it builds in seconds and never builds Bevy.
//! - `commands.md` needs the syntax of the commands, which the code computes (the names of the
//!   rules, of the weathers...): a test of the client makes it
//!   (`crates/client/src/solo/network/commands/reference.rs`), fails when it differs, and writes
//!   it when asked. `cargo xtask docs` runs that test; `--check` leaves it to the client's tests.
//! - `protocol.md` is `cargo xtask protocol`'s, written at each release.

use crate::cli;
use std::{fs, path::Path, process::Command};

/// A page made here: its path from the root of the repository, and how it is made.
type Page = (&'static str, fn(&Path) -> Result<String, String>);

const PAGES: [Page; 1] = [("docs/reference/cli.md", cli::page)];

/// The page the client's test makes.
pub const COMMANDS: &str = "docs/reference/commands.md";

/// The variable that makes that test write the page.
const WRITE_REFERENCE: &str = "RUSTCRAFT_WRITE_REFERENCE";

/// Writes the pages of the checkout at `root`, or with `check` tells which differ from the
/// code. The message says what was done.
pub fn run(root: &Path, check: bool) -> Result<String, String> {
    let mut stale = Vec::new();
    let mut done = Vec::new();
    for (path, make) in PAGES {
        let wanted = make(root)?;
        let file = root.join(path);
        let current = fs::read_to_string(&file).unwrap_or_default();
        if current == wanted {
            done.push(format!("{path} is up to date"));
        } else if check {
            stale.push(path);
        } else {
            fs::write(&file, wanted).map_err(|err| format!("{}: {err}", file.display()))?;
            done.push(format!("wrote {path}"));
        }
    }
    if check {
        if !stale.is_empty() {
            return Err(format!(
                "not up to date with the code: {}\nrun `cargo xtask docs` (or `just xtask docs`)",
                stale.join(", ")
            ));
        }
        done.push(format!(
            "{COMMANDS} is checked by the client's tests (solo::network::commands::reference)"
        ));
        return Ok(done.join("\n"));
    }
    write_commands(root)?;
    done.push(format!(
        "{COMMANDS} written by the client's test, if it differed"
    ));
    Ok(done.join("\n"))
}

/// Runs the client's test of the page of the commands, which writes it.
fn write_commands(root: &Path) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    eprintln!(
        "{COMMANDS}: running the client's test that writes it (it builds the client's tests)"
    );
    let status = Command::new(cargo)
        .args([
            "test",
            "--package",
            "client",
            "--lib",
            "--quiet",
            "solo::network::commands::reference::",
        ])
        .env(WRITE_REFERENCE, "1")
        .current_dir(root)
        .status()
        .map_err(|err| format!("cargo test: {err}"))?;
    match status.success() {
        true => Ok(()),
        false => Err(format!("{COMMANDS}: the client's test failed ({status})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> std::path::PathBuf {
        crate::repository()
    }

    #[test]
    fn the_pages_of_this_checkout_are_made_and_every_option_has_a_description() {
        // what breaks when the clap attributes take a form the reader misses
        let cli = cli::page(&root()).unwrap();
        for row in cli.lines().filter(|line| line.starts_with("| `-")) {
            let description = row.rsplit('|').nth(1).unwrap_or_default().trim();
            assert!(
                !description.is_empty(),
                "an option without a description: {row}"
            );
        }
    }
}
