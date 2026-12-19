# Install the game

## The launcher

The rustcraft launcher installs the game for you and keeps it up to date:

- [Windows](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-windows-x86_64-setup.exe):
  the installer. It installs the launcher for your account alone, without administrator rights, in
  `%LOCALAPPDATA%\Programs\rustcraft launcher`, with a Start menu shortcut and, if you keep the box
  ticked, one on the desktop; Installed apps uninstalls it and keeps your worlds. It is not signed
  yet: when Windows SmartScreen warns about it, choose "More info", then "Run anyway". The
  [launcher alone](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-windows-x86_64.exe)
  runs from any folder you can write to.
- [Linux](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-linux-x86_64.AppImage):
  an AppImage. Make it executable (`chmod +x rustcraft-launcher-linux-x86_64.AppImage`, or the
  file's properties), then run it; its first start adds it to the menu. It needs FUSE, as every
  AppImage; without it: `./rustcraft-launcher-linux-x86_64.AppImage --appimage-extract-and-run`.
  The [bare binary](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-linux-x86_64)
  works as well (`chmod +x rustcraft-launcher-linux-x86_64`).
- [macOS](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/rustcraft-launcher-macos-aarch64.dmg):
  a disk image, for Apple silicon (M1 and later) and macOS 11 or later. Open it and drag
  rustcraft launcher into Applications. It is signed ad hoc, not notarized by Apple, so macOS
  refuses to open it the first time ("Apple could not verify..."): open System Settings, Privacy &
  Security, and click **Open Anyway** below the message about it. Once is enough.

It installs the stable releases and the nightlies of the last 14 days, checks each download (SHA-256),
and keeps several versions side by side. An installation is a version (the newest stable, the newest
nightly, a fixed one, or the one the official server speaks) and a folder of worlds: the Stable
installation uses the game's own folder, so a player who had the game keeps their worlds, and the
others have a folder of their own unless told to share one. Before a version opens worlds saved by
an older one, it offers to back them up. Account, keys, video, sound and skin are shared between the
installations. After a crash it shows the end of the log, relaunches, or plays the version before.
It updates itself. Its own files are in `~/.local/share/rustcraft-launcher`
(`%APPDATA%\rustcraft-launcher` on Windows).

## iPhone and iPad

The app is not in the App Store: [Play on an iPhone or an iPad](./iphone.md) says how to install it
with your own Apple ID from a computer, or to play in Safari.

## Android

The Android app runs on Android 10 or later, with Vulkan: solo worlds, the Abyss and the servers of
the official network. It is not on a store: download the APK from
[the download page](https://rustcraft.dev/download/) on the phone (the latest release's, else the
nightly's), open it and allow the browser to install apps. Every APK is signed with the same key,
so a newer one installs over the old one and keeps your worlds; one you built yourself (`just
android`, [apps/android/README.md](https://github.com/rustcraft-dev/rustcraft/blob/main/apps/android/README.md))
has another key, and must be uninstalled once before the downloaded one goes in. The touch controls are in [Controls](https://rustcraft.dev/wiki/guides/controls#on-a-touchscreen).

## In a browser

[play.rustcraft.dev](https://play.rustcraft.dev) plays in a browser with WebGPU: the official
server and the servers you join, with your account; no solo world. On an iPhone, see
[Play on an iPhone or an iPad](./iphone.md#in-safari).

## By hand

You can download the game for **Windows**, **Linux** and **macOS** (Apple silicon, M1 and later) from the [Releases page](https://github.com/rustcraft-dev/rustcraft/releases) of the GitHub repository.

Once downloaded, extract the archive for your operating system. Run `bin/rustcraft` (`bin\rustcraft.exe` on Windows). Keep the `data` folder next to `bin`. `SHA256SUMS.txt` of a release holds the checksums of the archives.

On Linux, the game and the launcher need glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 and
later; `ldd --version` prints it), and the game a GPU driver with Vulkan.

On macOS, the archive is for those who do without the launcher. It is not notarized by Apple, so
macOS refuses to open it at first ("Apple could not verify..."). Once the archive is extracted, let it through
from a terminal in its folder:

```sh
xattr -dr com.apple.quarantine .
./bin/rustcraft
```

or open `bin/rustcraft` once, then click **Open Anyway** in System Settings, Privacy & Security.

## The nightly

The [nightly](https://github.com/rustcraft-dev/rustcraft/releases/tag/nightly) is the game as it is being
made, built again each night something changed and its tests passed:

- [Linux](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly/rustcraft-nightly-linux-x86_64.tar.gz)
- [Windows](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly/rustcraft-nightly-windows-x86_64.zip)
- [macOS](https://github.com/rustcraft-dev/rustcraft/releases/download/nightly/rustcraft-nightly-macos-aarch64.tar.gz)
  (Apple silicon; see above to open it)

These links always give the last one. It has the next version's changes early, and its bugs: the page
of the nightly lists the newest changes, and the main menu says which one you play
(`v0.27.0-nightly.20261210`). It uses the same game folder as the stable game: copy the worlds you
care for first ([Saves](./saves.md)), since an older version may not open a world played in a newer
one. To play with a friend, both of you need the same version.

## Updating

A new version is a new archive: extract it over the old folder, or beside it. The worlds and the
settings are not in that folder but in the game folder ([Saves](./saves.md)), so they stay.
Players who join the same world need the same version.

To build the game from its sources instead, see [Build the game](../tutorials/first-build.md).
