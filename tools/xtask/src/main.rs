//! `cargo xtask <task>`: the tasks of the repository that need logic (the `Justfile` keeps the
//! aliases). Standard library only.

mod cli;
mod docs;
mod fragments;
mod json;
mod layers;
mod notes;
mod protocol;
mod release;
mod ship;
mod size;
mod version;

// the same file the build script of `crates/protocol` compiles: one definition of the number
#[allow(dead_code)]
#[path = "../../../crates/protocol/src/version.rs"]
mod protocol_version;

// the same file the build script of the game names its build with: one definition of a version
#[allow(dead_code)]
#[path = "../../../crates/game/src/version.rs"]
mod game_version;

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

const HELP: &str = "\
cargo xtask <task>

Tasks:
  changelog [--check | --regenerate]
      Checks the fragments of changelog.d/ (header, kind, area, text) and prints what the
      next version's page would say. --check prints nothing but the errors. --regenerate
      writes CHANGELOG.md and docs/releases/README.md again from the pages of the versions
      (after a page was corrected by hand), and releases nothing.

  release <version> [--date YYYY-MM-DD] [--summary <text>]
      Assembles the fragments into a version, in the working tree only:
        1. writes docs/releases/<version>.md, grouped by kind then area;
        2. regenerates CHANGELOG.md (the last 5 versions), docs/releases/README.md and
           docs/reference/protocol.md;
        3. sets the version of the workspace (Cargo.toml and Cargo.lock);
        4. removes the fragments it used.
      It creates no commit, no tag and no pull request: look at the diff, commit it as
      `release: <version>`, then tag. <version> is x.y or x.y.z; x.y.0 is written x.y.

  protocol [--check | --print]
      Regenerates docs/reference/protocol.md from crates/protocol/changes/. --check fails
      when the page is not up to date, and writes nothing. --print writes nothing and prints
      the PROTOCOL_ID and the PROTOCOL_HASH the build counts from that folder (`151
      0x0123456789abcdef`): what the browser game's version.json tells (.github/workflows/web.yml).

  version [--nightly [--date YYYYMMDD] | --tag <tag>]
      Prints the version of a channel, from the version of the workspace: x.y.z for a
      stable release, x.(y+1).0-nightly.YYYYMMDD for the nightly of that day (today, UTC,
      without --date). A build given it in RUSTCRAFT_VERSION shows it (crates/game/build.rs).
      --tag fails unless <tag> names this version (v0.27, v0.27.1) and it has its page.

  notes [<version>]
      Prints the notes of a GitHub release, cut to what GitHub takes: the page of a version
      released, or, without a version, the newest fragments of changelog.d/ (the nightly).

  docs [--check]
      Writes the generated pages of docs/reference/: cli.md (the options of the game, from its
      clap Args) and commands.md (through a test of the client, which builds the client's
      tests). --check fails when cli.md differs from the code, and writes nothing; commands.md
      is checked by that test of the client.

  layers
      Checks with `cargo metadata` that each crate of the workspace depends only on crates of
      the layers under its own (tools/xtask/src/layers.rs), and prints the layers.

  size
      Lists the source files over 1500 lines, the longest first. Blocks nothing.

  ship <stage | channel | promote | withdraw | sign | verify | upload> [options] [--dry-run]
      Publishes a release to the Forge (docs/reference/forge.md), from a staging folder
      (--out, `forge` by default) that mirrors the Forge's `v1/`. --dry-run writes and sends
      nothing, and says what it would.
      stage --dist DIR --version V --channel stable|nightly [--commit C] [--notes FILE]
            [--built-at TIME] [--protocol-id N --protocol-hash 0xHEX] [--world-format N]
            [--launcher-version 0.N] [--zstd-level 15] [--forge-url URL [--public-key HEX]]
          Unpacks the archives of DIR (as archives.yml builds them) into blobs named by
          the SHA-256 of their content, compressed by zstd when that saves 5 % or more, and
          writes v1/releases/V.json. What is not given is read from git at the commit (HEAD
          by default); the time is the commit's. With --forge-url, the blobs of the newest
          releases there are neither compressed nor staged again (remote-blobs.txt).
      channel --channel C (--forge-url URL | --from FILE | --new) [--withdraw V]...
            [--public-key HEX]
          Writes v1/channels/C.json again: the releases of the Forge's channel of now (its
          signature checked), the ones staged, without the withdrawn and the nightlies more
          than 14 days older than the newest.
      promote --version V --forge-url URL [--public-key HEX]
          Writes v1/channels/stable.json again with the nightly V of the Forge in it (its
          signature checked); the first promotion starts the channel.
      withdraw --version V --forge-url URL [--public-key HEX]
          Writes again, without V, the channel of the Forge that lists it (as channel
          --withdraw).
      sign (--key PEM | --key-env VAR) [--check-embedded]
          Signs the launcher's binaries of the staged releases, then every staged manifest
          (`.sig` beside it). The key is LAUNCHER_SIGNING_KEY's without one. --check-embedded
          refuses a key the launcher does not embed.
      verify [--public-key HEX]
          Checks every signature of the staging folder, with the launcher's key by default.
      upload --host HOST [--user forge] [--ssh-key FILE] [--known-hosts FILE] [--prefix P]
          Sends by rsync the blobs, then the releases, then the channels, under P (`test/`
          for a try) or the Forge's root.

  help
      This text.
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&repository(), &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The root of the repository: two folders above this crate.
pub(crate) fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("tools/xtask is two folders under the root")
        .to_path_buf()
}

fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (task, rest) = match args.split_first() {
        Some((task, rest)) => (task.as_str(), rest),
        None => ("help", &[][..]),
    };
    match task {
        "changelog" => {
            let flag = match rest {
                [] => None,
                [flag] if ["--check", "--regenerate"].contains(&flag.as_str()) => {
                    Some(flag.as_str())
                }
                _ => {
                    return Err(format!(
                        "expected nothing, --check or --regenerate, got: {}",
                        rest.join(" ")
                    ))
                }
            };
            let fragments = fragments::read_all(root)?;
            match flag {
                Some("--check") => {}
                Some(_) => {
                    release::write_changelog(root)?;
                    println!("wrote CHANGELOG.md and {}/README.md", release::RELEASES);
                }
                None => print!(
                    "{}",
                    release::preview(&fragments, protocol::version(root)?.id)
                ),
            }
            Ok(())
        }
        "release" => {
            let options = release::Options::parse(rest)?;
            let done = release::release(root, &options)?;
            println!("{done}");
            Ok(())
        }
        "protocol" => match rest {
            [flag] if flag == "--print" => {
                let version = protocol::version(root)?;
                println!("{} {:#018x}", version.id, version.hash);
                Ok(())
            }
            _ => {
                let check = only_flag(rest, "--check")?;
                protocol::write_page(root, check).map(|message| println!("{message}"))
            }
        },
        "version" => {
            let options = version::Options::parse(rest)?;
            println!("{}", version::version(root, &options)?);
            Ok(())
        }
        "notes" => notes::notes(root, rest).map(|notes| print!("{notes}")),
        "docs" => {
            let check = only_flag(rest, "--check")?;
            docs::run(root, check).map(|message| println!("{message}"))
        }
        "layers" => {
            if !rest.is_empty() {
                return Err(format!("expected nothing, got: {}", rest.join(" ")));
            }
            layers::check(root).map(|report| print!("{report}"))
        }
        "size" => {
            if !rest.is_empty() {
                return Err(format!("expected nothing, got: {}", rest.join(" ")));
            }
            size::report(root).map(|report| print!("{report}"))
        }
        "ship" => ship::run(root, rest),
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown task `{other}`\n\n{HELP}")),
    }
}

/// Whether `args` is the single flag `flag`; nothing else is taken.
fn only_flag(args: &[String], flag: &str) -> Result<bool, String> {
    match args {
        [] => Ok(false),
        [one] if one == flag => Ok(true),
        _ => Err(format!(
            "expected nothing or {flag}, got: {}",
            args.join(" ")
        )),
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU32, Ordering},
    };

    /// A folder of its own under the temporary folder of the system, removed when dropped.
    pub struct Scratch(pub PathBuf);

    impl Scratch {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "rustcraft-xtask-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// Writes `text` to the file `relative` of the folder, with its parents.
        pub fn write(&self, relative: &str, text: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        pub fn read(&self, relative: &str) -> String {
            fs::read_to_string(self.0.join(relative))
                .unwrap_or_else(|err| panic!("{relative}: {err}"))
        }

        pub fn exists(&self, relative: &str) -> bool {
            self.0.join(relative).exists()
        }

        pub fn root(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn an_unknown_task_or_a_stray_argument_is_refused_with_the_reason() {
        let scratch = testing::Scratch::new();

        let unknown = run(scratch.root(), &args(&["relase"])).unwrap_err();
        assert!(unknown.contains("relase"), "{unknown}");
        let stray = run(scratch.root(), &args(&["protocol", "--chek"])).unwrap_err();
        assert!(stray.contains("--chek"), "{stray}");
    }

    #[test]
    fn the_help_says_that_a_release_creates_no_tag_and_no_pull_request() {
        // the promise of the task: whoever runs it must read it before running it
        assert!(HELP.contains("no tag"));
        assert!(HELP.contains("no pull request"));
    }
}
