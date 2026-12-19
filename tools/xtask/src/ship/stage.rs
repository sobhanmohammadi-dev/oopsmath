//! `ship stage`: a release of the archives built by .github/workflows/archives.yml, as the Forge
//! keeps it. Each archive is unpacked and each of its files written as a blob named by its SHA-256,
//! the archive whole too, then the release's manifest. A file that an earlier release holds the
//! same gives the same blob: it is sent once, ever.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    manifest::{
        check_channel, check_version, utc_time, Blob, Encoding, InstalledFile, Launcher,
        LauncherFile, Platform, Protocol, Release, Stored, ROOT,
    },
    sha256,
    sign::Temporary,
};
use crate::protocol_version::ProtocolVersion;

/// The end of the name of each archive, after `rustcraft-<name>-`, by the key of its platform (the
/// system and the processor, apps/launcher/src/paths.rs `platform_key`), as nightly_release.py
/// ARCHIVES names them. Every one is required.
pub const ARCHIVES: [(&str, &str); 3] = [
    ("linux-x86_64", "linux-x86_64.tar.gz"),
    ("windows-x86_64", "windows-x86_64.zip"),
    ("macos-aarch64", "macos-aarch64.tar.gz"),
];
/// Archives kept whole only when they were built: not installed file by file.
pub const WHOLE_ARCHIVES: [(&str, &str); 2] = [
    ("ios-aarch64", "ios-aarch64.ipa"),
    ("android-aarch64", "android-aarch64.apk"),
];
pub const LAUNCHER: &str = "rustcraft-launcher";
/// The launcher's files it updates itself from, by the key its signature names (as
/// nightly_release.py LAUNCHERS).
pub const LAUNCHERS: [(&str, &str); 4] = [
    ("linux-x86_64", "rustcraft-launcher-linux-x86_64"),
    ("windows-x86_64", "rustcraft-launcher-windows-x86_64.exe"),
    (
        "linux-x86_64-appimage",
        "rustcraft-launcher-linux-x86_64.AppImage",
    ),
    (
        "macos-aarch64",
        "rustcraft-launcher-macos-aarch64.app.tar.gz",
    ),
];
/// For a first install only, not signed.
pub const INSTALLERS: [(&str, &str); 2] = [
    (
        "windows-x86_64",
        "rustcraft-launcher-windows-x86_64-setup.exe",
    ),
    ("macos-aarch64", "rustcraft-launcher-macos-aarch64.dmg"),
];
/// Where the format of saved worlds was, or will be after the move of the folders, newest first.
const WORLD_FORMAT: [&str; 2] = [
    "crates/shared/src/world/meta.rs",
    "shared/src/world/meta.rs",
];
const CHANGES: &str = "crates/protocol/changes";

#[derive(Debug, Default)]
pub struct Options {
    pub dist: PathBuf,
    pub out: PathBuf,
    pub version: String,
    pub channel: String,
    /// A commit, `HEAD` by default; what is not given is read from git at it.
    pub commit: Option<String>,
    pub built_at: Option<String>,
    pub notes: Option<PathBuf>,
    pub protocol: Option<Protocol>,
    pub world_format: Option<u64>,
    pub launcher_version: Option<String>,
    /// The zstd level the blobs are compressed at.
    pub zstd_level: u32,
    /// How the Forge already stores some blobs (`channel::known_blobs`): those are neither
    /// compressed nor staged again.
    pub known: BTreeMap<String, Stored>,
    pub dry_run: bool,
}

/// The zstd level by default: about 4 times smaller than 19 for 11 % more (measured on the
/// game's binary of 2026-12-14: 390 MB to 62 MB in 13.5 s on 4 threads).
pub const ZSTD_LEVEL: u32 = 15;

/// What a stage did, for its summary.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Files of the installations and archives, counted per platform.
    pub files: usize,
    pub bytes: u64,
    /// Distinct blobs of the release, and their bytes.
    pub blobs: usize,
    pub blob_bytes: u64,
    /// What the distinct blobs take once stored.
    pub stored_bytes: u64,
    /// Blobs that were in neither the staging folder nor the Forge before: what is sent.
    pub new_blobs: usize,
    pub new_bytes: u64,
    pub new_stored_bytes: u64,
    /// Blobs the Forge holds already.
    pub remote_blobs: usize,
    /// Bytes of the installed files that two platforms or more share.
    pub shared_bytes: u64,
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |err| format!("{}: {err}", path.display())
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|err| format!("git: {err}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The protocol of `commit`, counted from git as the build counts it.
pub fn protocol_at(root: &Path, commit: &str) -> Result<Protocol, String> {
    let names = git(
        root,
        &["ls-tree", "--name-only", &format!("{commit}:{CHANGES}")],
    )?;
    let names: Vec<&str> = names.lines().filter(|name| *name != "README.md").collect();
    let version = ProtocolVersion::of_changes(&names)?;
    Ok(Protocol {
        id: version.id,
        hash: version.hash,
    })
}

/// The format of saved worlds at `commit`.
pub fn world_format_at(root: &Path, commit: &str) -> Result<u64, String> {
    for path in WORLD_FORMAT {
        let Ok(source) = git(root, &["show", &format!("{commit}:{path}")]) else {
            continue;
        };
        let found = source.lines().find_map(|line| {
            line.trim()
                .strip_prefix("pub const FORMAT_VERSION: u32 = ")?
                .strip_suffix(';')?
                .parse()
                .ok()
        });
        if let Some(format) = found {
            return Ok(format);
        }
    }
    Err(format!(
        "no FORMAT_VERSION at {commit}: say where it went in ship/stage.rs"
    ))
}

/// The time of `commit`, UTC.
pub fn commit_time(root: &Path, commit: &str) -> Result<String, String> {
    let seconds = git(root, &["show", "-s", "--format=%ct", commit])?;
    let seconds: i64 = seconds
        .parse()
        .map_err(|_| format!("git gives no time for {commit}"))?;
    Ok(utc_time(seconds))
}

/// Fills what the options leave out from git, at the commit.
pub fn resolve(root: &Path, options: &mut Options) -> Result<(), String> {
    let commit = options.commit.clone().unwrap_or_else(|| "HEAD".into());
    let full = git(root, &["rev-parse", &format!("{commit}^{{commit}}")]);
    let commit = match full {
        Ok(full) => full,
        // a commit this shallow checkout does not hold: only its name is used
        Err(_) if commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()) => commit,
        Err(err) => return Err(err),
    };
    if options.built_at.is_none() {
        options.built_at = Some(commit_time(root, &commit)?);
    }
    if options.protocol.is_none() {
        options.protocol = Some(protocol_at(root, &commit)?);
    }
    if options.world_format.is_none() {
        options.world_format = Some(world_format_at(root, &commit)?);
    }
    options.commit = Some(commit);
    Ok(())
}

/// The one file of `dist` whose name is `rustcraft-<anything>-<ending>`, not the launcher's.
fn archive(dist: &[PathBuf], ending: &str) -> Result<Option<PathBuf>, String> {
    let found: Vec<&PathBuf> = dist
        .iter()
        .filter(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            name.starts_with("rustcraft-")
                && !name.starts_with(&format!("{LAUNCHER}-"))
                && name.ends_with(&format!("-{ending}"))
        })
        .collect();
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some((*one).clone())),
        more => Err(format!(
            "more than one archive ends with -{ending}: {more:?}"
        )),
    }
}

/// Where the blobs go, and what they already hold.
struct Blobs {
    folder: PathBuf,
    dry_run: bool,
    /// The zstd level blobs are compressed at.
    level: u32,
    /// How each blob of this stage is stored.
    stored: BTreeMap<String, Stored>,
    /// The blobs the Forge holds already, which are neither compressed nor staged again.
    known: BTreeMap<String, Stored>,
    /// Those of `known` this release cites.
    remote: BTreeSet<String>,
    /// Where a dry run compresses, to measure.
    scratch: Option<Temporary>,
    summary: Summary,
}

/// The least a compression must save for a blob to be stored compressed: 5 %.
const WORTH: (u64, u64) = (95, 100);

impl Blobs {
    /// How the blob `target`, staged before, of the content `sha256` and `size`, is stored.
    fn stored_before(target: &Path, sha256: &str, size: u64) -> Result<Stored, String> {
        let length = fs::metadata(target).map_err(io(target))?.len();
        if length == size && sha256::of_file(target)?.0 == sha256 {
            return Ok(Stored::identity(size));
        }
        Ok(Stored {
            encoding: Encoding::Zstd,
            size: length,
        })
    }

    /// Keeps `path` as the blob `sha256`, compressed when that saves enough: the uncompressed
    /// file moved there when `movable` (a file unpacked for this stage), else linked or copied.
    /// A blob staged or on the Forge already is left as it is.
    fn keep(
        &mut self,
        path: &Path,
        sha256: &str,
        size: u64,
        movable: bool,
    ) -> Result<Stored, String> {
        if let Some(stored) = self.stored.get(sha256) {
            return Ok(*stored);
        }
        self.summary.blobs += 1;
        self.summary.blob_bytes += size;
        let target = self.folder.join(sha256);
        let stored = if let Some(stored) = self.known.get(sha256).copied() {
            self.remote.insert(sha256.to_string());
            self.summary.remote_blobs += 1;
            stored
        } else if target.is_file() {
            Self::stored_before(&target, sha256, size)?
        } else {
            let stored = self.write(path, &target, sha256, size, movable)?;
            self.summary.new_blobs += 1;
            self.summary.new_bytes += size;
            self.summary.new_stored_bytes += stored.size;
            stored
        };
        self.summary.stored_bytes += stored.size;
        self.stored.insert(sha256.to_string(), stored);
        Ok(stored)
    }

    fn write(
        &mut self,
        path: &Path,
        target: &Path,
        sha256: &str,
        size: u64,
        movable: bool,
    ) -> Result<Stored, String> {
        let part = match &self.scratch {
            Some(scratch) => scratch.0.join("part"),
            None => self.folder.join(format!(".{sha256}.part")),
        };
        let _ = fs::remove_file(&part);
        let compressed = compress(path, &part, self.level)?;
        let stored = if compressed * WORTH.1 <= size * WORTH.0 {
            Stored {
                encoding: Encoding::Zstd,
                size: compressed,
            }
        } else {
            let _ = fs::remove_file(&part);
            if !self.dry_run {
                let moved = movable && fs::rename(path, &part).is_ok();
                if !moved && fs::hard_link(path, &part).is_err() {
                    fs::copy(path, &part).map_err(io(path))?;
                }
            }
            Stored::identity(size)
        };
        if self.dry_run {
            let _ = fs::remove_file(&part);
            return Ok(stored);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&part, fs::Permissions::from_mode(0o644)).map_err(io(&part))?;
        }
        fs::rename(&part, target).map_err(io(target))?;
        Ok(stored)
    }

    fn file(&mut self, path: &Path, name: &str) -> Result<Blob, String> {
        let (sha256, size) = sha256::of_file(path)?;
        let stored = self.keep(path, &sha256, size, false)?;
        self.summary.files += 1;
        self.summary.bytes += size;
        Ok(Blob {
            name: name.to_string(),
            sha256,
            size,
            stored,
        })
    }
}

/// `path` compressed by zstd into `into`, with every processor; the size written.
fn compress(path: &Path, into: &Path, level: u32) -> Result<u64, String> {
    let out = Command::new("zstd")
        .arg(format!("-{level}"))
        .args(["-T0", "-q", "-f", "--no-progress", "-o"])
        .arg(into)
        .arg(path)
        .output()
        .map_err(|err| format!("zstd: {err}: install zstd"))?;
    if !out.status.success() {
        return Err(format!(
            "zstd {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(fs::metadata(into).map_err(io(into))?.len())
}

/// The file beside the staged Forge that lists the blobs a staged release cites but the Forge
/// holds already: `upload` does not look for them in `v1/blobs/`.
pub const REMOTE: &str = "remote-blobs.txt";

/// Unpacks `archive` into the empty folder `into`.
fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    fs::create_dir_all(into).map_err(io(into))?;
    let name = archive.to_string_lossy();
    let mut command = if name.ends_with(".zip") {
        let mut command = Command::new("unzip");
        command.arg("-qo").arg(archive).arg("-d").arg(into);
        command
    } else {
        let mut command = Command::new("tar");
        command.arg("-xzf").arg(archive).arg("-C").arg(into);
        command
    };
    let out = command
        .output()
        .map_err(|err| format!("unpacking {name}: {err}"))?;
    if !out.status.success() {
        return Err(format!(
            "unpacking {name}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// The files under `folder`, by their path from it with `/`, sorted. A link is refused: an
/// installation is made of files only.
fn walk(folder: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(io(&dir))? {
            let entry = entry.map_err(io(&dir))?;
            let path = entry.path();
            let kind = entry.file_type().map_err(io(&path))?;
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let relative = path.strip_prefix(folder).expect("under the folder");
                let parts: Vec<String> = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                found.push((parts.join("/"), path));
            } else {
                return Err(format!("{}: a link in an archive", path.display()));
            }
        }
    }
    found.sort();
    Ok(found)
}

fn executable(path: &Path, relative: &str) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
            return true;
        }
    }
    // a zip made on Windows carries no mode
    let _ = path;
    relative.ends_with(".exe")
}

/// Stages the release; returns it with what was written.
pub fn stage(root: &Path, mut options: Options) -> Result<(Release, Summary), String> {
    check_version(&options.version)?;
    check_channel(&options.channel)?;
    if options.channel == "nightly" && !options.version.contains("-nightly.") {
        return Err(format!("{} is not a nightly's version", options.version));
    }
    resolve(root, &mut options)?;
    let notes = match &options.notes {
        Some(path) => fs::read_to_string(path).map_err(io(path))?,
        None => String::new(),
    };

    let mut dist: Vec<PathBuf> = fs::read_dir(&options.dist)
        .map_err(io(&options.dist))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    dist.sort();

    let forge = options.out.join(ROOT);
    let blobs_folder = forge.join("blobs");
    let work = options.out.join(".work");
    if !options.dry_run {
        fs::create_dir_all(&blobs_folder).map_err(io(&blobs_folder))?;
        fs::create_dir_all(forge.join("releases")).map_err(io(&forge))?;
    }
    let _ = fs::remove_dir_all(&work);
    let mut blobs = Blobs {
        folder: blobs_folder,
        dry_run: options.dry_run,
        level: options.zstd_level,
        stored: BTreeMap::new(),
        known: std::mem::take(&mut options.known),
        remote: BTreeSet::new(),
        scratch: if options.dry_run {
            Some(Temporary::new()?)
        } else {
            None
        },
        summary: Summary::default(),
    };

    let mut platforms = BTreeMap::new();
    // the platforms each installed blob is in, and its size
    let mut owners: BTreeMap<String, (BTreeSet<String>, u64)> = BTreeMap::new();
    for (key, ending) in ARCHIVES {
        let path = archive(&dist, ending)?.ok_or_else(|| {
            format!(
                "no archive rustcraft-*-{ending} in {}",
                options.dist.display()
            )
        })?;
        let name = path
            .file_name()
            .expect("a file")
            .to_string_lossy()
            .into_owned();
        let archive = blobs.file(&path, &name)?;
        let unpacked = work.join(key);
        unpack(&path, &unpacked)?;
        let mut files = Vec::new();
        for (relative, file) in walk(&unpacked)? {
            let (sha256, size) = sha256::of_file(&file)?;
            let executable = executable(&file, &relative);
            let stored = blobs.keep(&file, &sha256, size, true)?;
            blobs.summary.files += 1;
            blobs.summary.bytes += size;
            let owner = owners
                .entry(sha256.clone())
                .or_insert((BTreeSet::new(), size));
            owner.0.insert(key.to_string());
            files.push(InstalledFile {
                path: relative,
                sha256,
                size,
                executable,
                stored,
            });
        }
        let _ = fs::remove_dir_all(&unpacked);
        platforms.insert(
            key.to_string(),
            Platform {
                archive,
                files: Some(files),
            },
        );
    }
    for (key, ending) in WHOLE_ARCHIVES {
        if let Some(path) = archive(&dist, ending)? {
            let name = path
                .file_name()
                .expect("a file")
                .to_string_lossy()
                .into_owned();
            let archive = blobs.file(&path, &name)?;
            platforms.insert(
                key.to_string(),
                Platform {
                    archive,
                    files: None,
                },
            );
        }
    }
    let _ = fs::remove_dir_all(&work);
    blobs.summary.shared_bytes = owners
        .values()
        .filter(|(platforms, _)| platforms.len() > 1)
        .map(|(_, size)| size)
        .sum();

    let launcher = match &options.launcher_version {
        None => None,
        Some(version) => {
            let mut files = BTreeMap::new();
            for (key, name) in LAUNCHERS {
                let path = options.dist.join(name);
                if !path.is_file() {
                    return Err(format!(
                        "{name} is missing from {}: a launcher is kept whole or not at all",
                        options.dist.display()
                    ));
                }
                let blob = blobs.file(&path, name)?;
                files.insert(
                    key.to_string(),
                    LauncherFile {
                        blob,
                        signature: None,
                    },
                );
            }
            let mut installers = BTreeMap::new();
            for (key, name) in INSTALLERS {
                let path = options.dist.join(name);
                if path.is_file() {
                    installers.insert(key.to_string(), blobs.file(&path, name)?);
                } else {
                    eprintln!("ship stage: no {name}: the launcher is kept without it");
                }
            }
            Some(Launcher {
                version: version.clone(),
                files,
                installers,
            })
        }
    };

    let release = Release {
        version: options.version.clone(),
        channel: options.channel.clone(),
        commit: options.commit.clone().expect("resolved"),
        built_at: options.built_at.clone().expect("resolved"),
        protocol: options.protocol.clone(),
        world_format: options.world_format,
        notes,
        platforms,
        launcher,
    };
    if !options.dry_run {
        let path = forge.join(Release::path(&release.version));
        let text = release.to_json();
        // the signatures of a launcher already signed stay: `sign` writes the same again
        let kept = fs::read_to_string(&path)
            .ok()
            .and_then(|old| Release::parse(&old).ok())
            .filter(|old| same_but_signatures(old, &release));
        if kept.is_none() {
            fs::write(&path, text).map_err(io(&path))?;
            let _ = fs::remove_file(path.with_extension("json.sig"));
        }
        // what the Forge holds already, beside the ones of other stages in this folder
        let list = options.out.join(REMOTE);
        let mut remote: BTreeSet<String> = fs::read_to_string(&list)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();
        remote.extend(blobs.remote.iter().cloned());
        let text: String = remote.iter().map(|sha256| format!("{sha256}\n")).collect();
        fs::write(&list, text).map_err(io(&list))?;
    }
    Ok((release, blobs.summary))
}

/// Whether `old` is `new` once signed.
fn same_but_signatures(old: &Release, new: &Release) -> bool {
    let mut unsigned = old.clone();
    if let Some(launcher) = &mut unsigned.launcher {
        for file in launcher.files.values_mut() {
            file.signature = None;
        }
    }
    &unsigned == new
}
