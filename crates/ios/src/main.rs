//! The game on iOS (`docs/play/iphone.md`): the executable of `rustcraft.app`, which
//! runs the client, as the desktop's binary
//! (`crates/game`) does. winit starts UIKit from Bevy's event loop: no Objective-C nor Xcode
//! project is needed, only the bundle `tools/dev/ios.sh` makes.
//!
//! The bundle is read only, and holds the game's data as a release does beside its binary:
//! `rustcraft.app/data`, read as `bin/../data` from `BEVY_ASSET_ROOT=rustcraft.app/bin`. The
//! game's files go to the app's container, which iOS names in `HOME`: saves and settings under
//! `Library/Application Support/rustcraft` (`rc_core::paths`), the compiled mods under
//! `Library/Caches`, which iOS may empty. `Documents/`, which the Files app shows, gets the report
//! of a crash and may hold `launch-args.txt`, the client's options for a test.

#[cfg(target_os = "ios")]
fn main() {
    use std::path::PathBuf;

    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let bundle = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let documents = home.join("Documents");
    let _ = std::fs::create_dir_all(&documents);
    report_panics_in(documents.join("crash.txt"));
    // at the start, before the game makes any thread
    std::env::set_var("XDG_CACHE_HOME", home.join("Library/Caches"));
    std::env::set_var("BEVY_ASSET_ROOT", bundle.join("bin"));
    match std::fs::read_to_string(documents.join("launch-args.txt")) {
        Ok(args) => std::env::set_var("RUSTCRAFT_ARGS", args.trim()),
        Err(_) => std::env::remove_var("RUSTCRAFT_ARGS"),
    }
    // the game folder, which the game writes its files into without making it: on the desktop
    // the installation does
    let game_folder = shared::paths::default_game_folder_paths().game_folder_path;
    if let Err(err) = std::fs::create_dir_all(&game_folder) {
        panic!(
            "the game folder {} could not be made: {err}",
            game_folder.display()
        );
    }

    // the commit the app was built from (`tools/dev/ios.sh`)
    let commit = option_env!("RUSTCRAFT_COMMIT").unwrap_or("unknown");
    let dirty = option_env!("RUSTCRAFT_DIRTY") == Some("1");
    client::set_build(
        commit,
        option_env!("RUSTCRAFT_BRANCH").unwrap_or("unknown"),
        dirty,
    );
    let _ = client::run();
    // iOS ends an app by killing it; winit's event loop never returns on its own
    std::process::exit(0);
}

/// Writes the message and the place of a panic to `file` before the default hook runs: an app
/// has no terminal, and the Files app shows `Documents/`.
#[cfg(target_os = "ios")]
fn report_panics_in(file: std::path::PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let report = format!(
            "{}\nthread '{}': {info}\n{}\n",
            option_env!("RUSTCRAFT_COMMIT").unwrap_or("unknown"),
            thread.name().unwrap_or("?"),
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::write(&file, report);
        previous(info);
    }));
}

/// Built for iOS only: elsewhere there is nothing to run.
#[cfg(not(target_os = "ios"))]
fn main() {}
