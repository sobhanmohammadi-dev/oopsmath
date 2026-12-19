# Telemetry: crashes and performance

What the game, its launcher and the servers of the hub tell the hub when the player agreed: every
crash with what explains it, every stay in a world with its measures. The hub's side (routes,
limits, retention, admin pages): `apps/hub/README.md`, "Performance telemetry" and "Crash reports".

## Who agreed

`rc_telemetry::consent`. The choice of a game (Video → "Performance and crash data") is *My
account*, *On* or *Off*. *My account*, the default, follows the switch of the account page of the
website (`PUT /v1/account/telemetry`), which the game reads at its start, at a login and every 5
minutes (`GET /v1/me`, `crates/client/src/perf_report/telemetry/consent.rs`). The choice and the last
answer are in `telemetry.json` of the game folder, so a crash of the start is sent too. A player
who had turned the performance data on before that file existed stays *On*. Logged out, *My
account* sends nothing.

The launcher shares `telemetry.json` between its installations, with the other settings.

## A run and its watcher

`rc_telemetry::run`. Each process of the game keeps a folder, `telemetry/runs/<run>/`: who it is,
what it does each second (state, interface, window, camera, settings, the memory left on the
graphics card and in the computer), its log, each panic with
its stack, the signal or exception that killed it with its stack (`native`), how it ended. Each
line is handed to the system as it is written, so it outlives the process whatever ends it.

`rc_telemetry::watcher` is a second process of the same binary (`client --watch-run <folder>`),
started first thing. It reads a pipe whose other end the game holds: the system closes it when
the game dies. It then makes the `RunReport`, sends it at once with what the spool still holds,
and sends it again with the report the system wrote (macOS's `.ips`, `coredumpctl`'s stacks,
the line of the kernel that killed it for want of memory) when there is one. While the game runs it tells the hub of a panic the game goes on after, and of
a window in focus that says nothing for 20 s. What it cannot send waits in the spool for the next
start.

| How the run ended | `outcome` |
|---|---|
| Asked (window closed, Quit, its terminal closed), even killed while it closes | `quit` |
| A panic | `panic` |
| An error of the GPU or of the app, whatever panics after it | `error` |
| A signal, an exception of Windows | `signal` |
| It no longer answered, then ended | `hang` |
| The launcher saw it end before it was up | `no_start` |
| No word: killed, out of memory, power cut | `lost` |

Without the player's agreement the folder is deleted at the end, never sent.

A game that closes for a reason the player can act on says it (`Run::explain`): the watcher shows
it in a window of the system (`rc_telemetry::notice`), whether the player agreed or not. Today,
the memory of the graphics card being full: see `crates/client/src/world/rendering/video_memory.rs`,
which also warns before and draws the world less far. `RUSTCRAFT_VIDEO_MEMORY_PERCENT=10 just play`
gives the game a tenth of what is left on the card, to see it.

The others:

- **The launcher** (`apps/launcher/src/crash_report.rs`) names the run it starts (`RUSTCRAFT_RUN`) and,
  when it fails, sends its exit code and its output; the hub joins the two. It is all there is for
  a game that could not start.
- **Android** has no watcher: the next start of the app sends the run (`run::sweep`).
- **A browser page** sends its panics itself (`sendCrash` of `apps/web/play/index.html`).
- **A server of the hub** sends each panic from its hook (`crates/client/src/solo/perf/telemetry.rs`).

## A stay in a world

`crates/client/src/perf_report/telemetry/`. The first batch goes after 10 s, then one a minute; the whole
report goes when a moment struggles and at the end of every stay. A browser page measures nothing.

## What is left out

`rc_telemetry::scrub` takes the game folder, the home folder and the account's session out of
every text. The chat is never in the log.

## Reading a crash

The admin's Performance → Crashes page; for an agent, `just crash` (the list) and `just crash
<run>` (the whole report), or the digest, which names the runs. A test that really kills processes
each way: `cargo test -p rc_telemetry --test deaths`.
