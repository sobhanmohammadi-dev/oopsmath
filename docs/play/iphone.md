# Play on an iPhone or an iPad

rustcraft runs on iOS two ways:

- **The app**, `rustcraft.ipa`: the whole game, solo worlds included, with the touch controls of
  the Android app. It is not in the App Store and is not signed by rustcraft: you sign it with
  your own Apple ID, from a computer, and that signature lasts **7 days**. No Mac is needed.
- **The page** [play.rustcraft.dev](https://play.rustcraft.dev) in Safari: the multiplayer
  game only (no solo world), with nothing to install. See [In Safari](#in-safari) below.

## The app

### What you need

- An iPhone or an iPad with iOS 15 or later, and its USB cable.
- A free Apple ID (the one of the phone is fine; a second one keeps the first apart).
- A computer with Linux, Windows or macOS. The steps below are those of Linux.
- The app, from [rustcraft.dev/download](https://rustcraft.dev/download/): the `.ipa` of the
  latest [release](https://github.com/rustcraft-dev/rustcraft/releases/latest),
  `rustcraft-v<version>-ios-aarch64.ipa` when it has one, or the nightly's,
  `rustcraft-nightly-ios-aarch64.ipa` in the
  [nightly](https://github.com/rustcraft-dev/rustcraft/releases/tag/nightly). The artifact `ios`
  of a run of the [iOS workflow](https://github.com/rustcraft-dev/rustcraft/actions/workflows/ios.yml)
  is a zip that holds one too. A release's `.ipa` is in its `SHA256SUMS.txt` and attested as its
  archives (`gh attestation verify`). The steps below call it `rustcraft.ipa`.

### Install it from Linux with Impactor

[Impactor](https://github.com/claration/Impactor) (formerly Plume Impactor) signs an app with
your Apple ID and installs it over USB. Its repository was archived in December 2026: the last
release still works, and the alternatives are at the end of this page.

1. Install Impactor, from Flathub:

   ```sh
   flatpak install flathub dev.khcrysalis.PlumeImpactor
   ```

   It talks to the phone through **usbmuxd**, which most distributions install already
   (`systemctl status usbmuxd`; else install the package `usbmuxd`).
2. Plug the phone in with its cable, unlock it, and answer **Trust** to "Trust This Computer?"
   (then its code). Start Impactor after the phone is plugged in: usbmuxd may stop while no
   device is there, and Impactor would see none (unplug, plug again, restart Impactor).
3. In Impactor, sign in with your Apple ID (its password, then the code of the two-factor
   authentication that your other devices show). The password goes to Apple only. The first time,
   Impactor makes a development certificate for your Apple ID.
4. Give it the `.ipa` (drop it on the window, or choose it) and install it
   on the phone. It registers the phone and an app identifier of your own, signs the app, and
   installs it.
5. On the phone, the first time:
   - **Developer Mode** (iOS 16 and later): Settings, Privacy & Security, Developer Mode, turn it
     on. The phone restarts, then asks to confirm: **Turn On**. The switch shows only once an app
     signed for development was installed, so do it after step 4.
   - **Trust your Apple ID**: Settings, General, VPN & Device Management, your Apple ID under
     "Developer App", **Trust**.
6. Open rustcraft from the home screen. The first start takes a few seconds longer.

### Every 7 days

A free Apple ID's signature lasts 7 days: after it, the app no longer opens ("Unable to
verify..."), and your worlds stay on the phone. Plug the phone in and install the same `.ipa`
again (or a newer one) with Impactor before the 7 days are over: it replaces the app and keeps
its data. Impactor refreshes the apps it installed by itself when the phone is plugged in and
Impactor runs; on Linux it does so over USB only.

A free Apple ID also holds a few apps signed so at once (3) and a few new app identifiers a week:
installing the same app again uses none.

### Where the game keeps its files

- Worlds, settings and account: in the app, `Library/Application Support/rustcraft`. iOS backs
  them up with the phone. Deleting the app deletes them.
- The Files app, On My iPhone, rustcraft: `crash.txt`, what the game said when it last stopped
  by an error, to send with a bug report; and `launch-args.txt` if you put one there, the
  [options of the game](./command-line.md) on one line (`--touch`), read at each start.

### What differs from the other systems

- No vibration yet, and the links of the Codex do not open the browser.
- The keyboard of the phone opens when you touch a text field.
- Landscape only, as on Android.

### Other tools

- **SideStore** (with **AltServer-Linux** or Impactor to install it the first time) refreshes
  the apps from the phone itself, over Wi-Fi, without the computer each week.
- **Sideloadly** (Windows, macOS) and **AltStore** (Windows, macOS) do the same as Impactor.

Each of them takes the same `.ipa`: it is unsigned (signed ad hoc), as they expect.

## In Safari

[play.rustcraft.dev](https://play.rustcraft.dev) plays in Safari on iOS and iPadOS 26 or later,
which have WebGPU. It is the multiplayer game: the official network and the servers you join,
with your account; no solo world.

1. Open play.rustcraft.dev in Safari.
2. Share, then **Add to Home Screen**.
3. Open rustcraft from the home screen: full screen, in landscape, without the bars of Safari.

The fingers play from the first touch. The game keeps its settings and your account in the
page's storage, which iOS may clear for a page not opened for weeks: added to the home screen, it
is kept.

## For developers

`tools/dev/ios.sh build` builds the app on a Mac with Xcode (`--release` for a release build,
`--out DIR`), into `target/ios/rustcraft.ipa`; `.github/workflows/ios.yml` runs it on a macOS
runner after each nightly, for each stable release (called by `release.yml`), and by hand
(Actions, iOS, Run workflow). The executable is `crates/ios`, the client and the server it
embeds as on the desktop, with `cfg(target_os = "ios")` where iOS differs (`client::platform::IS_IOS`).
