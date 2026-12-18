//! The game: the single-player client.

fn main() -> client::AppExit {
    // this process may be the watcher of another one's run, which sends its report when it ends
    if rc_telemetry::watcher::ran() {
        return client::AppExit::Success;
    }
    // the commit the game was built from (`build.rs`), which the libraries do not embed: a commit
    // would rebuild them
    let dirty = env!("RUSTCRAFT_DIRTY") == "1";
    client::set_build(env!("RUSTCRAFT_COMMIT"), env!("RUSTCRAFT_BRANCH"), dirty);
    // the version of its channel and its notes (`build.rs`), for the menus
    client::set_release(
        env!("RUSTCRAFT_VERSION"),
        env!("RUSTCRAFT_CHANNEL"),
        include_str!(concat!(env!("OUT_DIR"), "/release-notes.md")),
    );
    client::run()
}
