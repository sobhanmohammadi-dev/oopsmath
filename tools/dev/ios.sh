#!/usr/bin/env bash
# The game on iOS (docs/play/iphone.md): builds `rustcraft.app` and the unsigned
# `rustcraft.ipa` that a sideloading tool signs with the player's Apple ID.
#
#   tools/dev/ios.sh build [--release] [--profile PROFILE] [--out DIR]
#   tools/dev/ios.sh check
#
# build (on macOS, with Xcode): the game's executable (`crates/ios`) for aarch64-apple-ios, then the bundle
# `DIR/Payload/rustcraft.app` (its Info.plist from crates/ios/Info.plist, its icons from the game's,
# the game's data as a release has it beside `bin/`), signed ad hoc, and `DIR/rustcraft.ipa`, the
# Payload folder zipped. DIR is `target/ios` by default. The executable is built in the `play`
# profile, `release` with --release; --profile names another Cargo profile.
# check: `cargo check` of the executable for aarch64-apple-ios. Its C dependencies need the SDK
# of iOS: on Linux, it checks the Rust of the crates that have none, then stops at the first that
# needs it.
#
# Environment: RUSTCRAFT_VERSION (the version the game says, as `cargo xtask version` prints it),
# RUSTCRAFT_COMMIT, RUSTCRAFT_BRANCH, RUSTCRAFT_DIRTY (else from git), IOS_MINIMUM (the lowest
# iOS, 15.0 by default).
set -euo pipefail

cd "$(dirname "$0")/../.."

TARGET=aarch64-apple-ios
APP=rustcraft

die() {
    echo "ios: $*" >&2
    exit 1
}

command=${1:-}
[ -n "$command" ] || die "usage: tools/dev/ios.sh build|check [options]"
shift

profile=play
out=target/ios
while [ $# -gt 0 ]; do
    case "$1" in
        --release) profile=release; shift ;;
        --profile) profile=${2:?--profile needs a Cargo profile}; shift 2 ;;
        --out) out=${2:?--out needs a folder}; shift 2 ;;
        *) die "unknown option $1" ;;
    esac
done

export IPHONEOS_DEPLOYMENT_TARGET=${IOS_MINIMUM:-15.0}
# The features of this package only: unified over the workspace (.cargo/config.toml), those of
# the desktop's (Bevy linked dynamically, the file watcher) would come along
export CARGO_RESOLVER_FEATURE_UNIFICATION=selected

add_target() {
    rustup target list --installed | grep -qx "$TARGET" || rustup target add "$TARGET"
}

# The commit the app shows and reports (`client::set_build`), as tools/dev/android.sh
name_the_build() {
    export RUSTCRAFT_COMMIT="${RUSTCRAFT_COMMIT:-$(git rev-parse --short=7 HEAD 2>/dev/null || echo unknown)}"
    export RUSTCRAFT_BRANCH="${RUSTCRAFT_BRANCH:-$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)}"
    if [ -z "${RUSTCRAFT_DIRTY:-}" ]; then
        RUSTCRAFT_DIRTY=0
        git diff --quiet HEAD 2>/dev/null || RUSTCRAFT_DIRTY=1
        export RUSTCRAFT_DIRTY
    fi
}

# The files of assets/ a release carries, as the asset pack of Android has them
# (tools/dev/web-pack.py), copied into the data folder `$1`
copy_data() {
    python3 - "$1" <<'PY'
import importlib.util
import shutil
import sys
from pathlib import Path

spec = importlib.util.spec_from_file_location("web_pack", "tools/dev/web-pack.py")
web_pack = importlib.util.module_from_spec(spec)
spec.loader.exec_module(web_pack)
assets, data = Path("assets"), Path(sys.argv[1])
paths = [p for p in web_pack.candidates(assets) if web_pack.packed(p)]
paths = sorted(set(paths))
size = 0
for path in paths:
    to = data / path
    to.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(assets / path, to)
    size += to.stat().st_size
print(f"ios: {len(paths)} files of data, {size / 1e6:.0f} MB", file=sys.stderr)
PY
}

# The icons of the home screen, from the game's (the largest drawn, 512 px), by sips
make_icons() {
    local app=$1 icon=assets/icons/hicolor/512x512/apps/rustcraft.png
    local name size
    for entry in AppIcon60x60@2x:120 AppIcon60x60@3x:180 AppIcon76x76@2x~ipad:152 \
        AppIcon83.5x83.5@2x~ipad:167; do
        name=${entry%%:*}
        size=${entry##*:}
        sips -z "$size" "$size" "$icon" --out "$app/$name.png" >/dev/null
    done
}

build() {
    [ "$(uname -s)" = Darwin ] || die "the app is built on macOS, with Xcode (its SDK of iOS)"
    command -v xcrun >/dev/null || die "no xcrun: install Xcode"
    name_the_build
    add_target

    tools/dev/cargo.sh build --target "$TARGET" -p rustcraft-ios --profile "$profile"
    local built=target/$TARGET/$profile/rustcraft-ios
    [ -f "$built" ] || die "no $built"

    local payload=$out/Payload
    local app=$payload/$APP.app
    rm -rf "$payload" "$out/$APP.ipa"
    mkdir -p "$app/bin"
    # Bevy reads the data as `bin/../data` (`BEVY_ASSET_ROOT`, crates/ios): `bin` must exist,
    # and a bundle keeps no empty folder
    echo "The data of the game is in ../data." >"$app/bin/README"
    cp "$built" "$app/$APP"
    xcrun strip -x "$app/$APP"
    copy_data "$app/data"
    cp docs/ASSETS.md LICENSE.txt "$app/"

    local version build_number
    version=${RUSTCRAFT_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}
    # CFBundleShortVersionString takes three numbers at most: the nightly's suffix goes
    version=${version%%-*}
    build_number=$(git rev-list --count HEAD 2>/dev/null || echo 1)
    sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build_number/" \
        -e "s/@MINIMUM_OS@/$IPHONEOS_DEPLOYMENT_TARGET/" crates/ios/Info.plist >"$app/Info.plist"
    plutil -lint "$app/Info.plist" >/dev/null
    printf 'APPL????' >"$app/PkgInfo"
    make_icons "$app"

    # Signed ad hoc, with no identity: the sideloading tool signs it again with the player's
    # Apple ID, and a bundle signed so shows any file changed after the build
    codesign --force --sign - --timestamp=none "$app"
    # a warning only: the sideloading tool signs the bundle again whatever this says
    codesign --verify --deep --strict "$app" || echo "ios: warning: codesign does not verify the bundle" >&2

    # an .ipa is the Payload folder zipped
    (cd "$out" && rm -f "$APP.ipa" && zip -qry "$APP.ipa" Payload)
    echo "ios: $out/$APP.ipa ($profile, $RUSTCRAFT_COMMIT, $(du -h "$out/$APP.ipa" | cut -f1))" >&2
}

check() {
    add_target
    tools/dev/cargo.sh check --target "$TARGET" -p rustcraft-ios
}

case "$command" in
    build) build ;;
    check) check ;;
    *) die "unknown command $command: build or check" ;;
esac
