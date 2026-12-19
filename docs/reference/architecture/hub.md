# Hub

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

The hub is a service apart (`apps/hub/`, its own Cargo workspace; `apps/hub/README.md` has its routes, options
and the deployment). It builds from the same toolchain and shares `crates/protocol` with the game, and
no game crate depends on it: a game talks to it over HTTPS and JSON.

| Part | Files | Role |
|------|-------|------|
| The hub | `apps/hub/src` (`accounts`, `sessions`, `certificates`, `admin`, `realms/`, `network/`, `hosting/`, `friends/`, `maintenance`) | axum over Postgres (`apps/hub/migrations`, applied at start). Accounts with Argon2id passwords and recovery codes, bearer sessions, certificates of devices signed with the hub's Ed25519 key, the list of revoked ones, the hosted worlds, the official network and the friends. |
| The realm agent | `apps/hub/realm-agent`, types in `apps/hub/agent-protocol` | The only holder of `docker.sock`. It takes newline-delimited JSON requests (`start`, `stop`, `status`, `archive`, `purge`) on a Unix socket, checks them against the game's names (`allowlist.rs`) and runs one container per world. |
| In the game | `crates/client/src/account` (`hub.rs` calls, `file.rs` is `account.ron`), `crates/client/src/network/hosted.rs`, `ui/menus/account.rs`, `ui/menus/multi/hosted*.rs`; `crates/client/src/solo/hub.rs` | The Account dialog and the Hosted worlds tab, and the server's side of `--auth hub` and `--realm`. |

Three flows cross the hub:

- **Joining a server with an account.** The client logs in (`POST /v1/sessions`), then a
  `Renewal` thread asks `POST /v1/certificates` for a certificate of its device key, valid 7 days,
  and renews it in the background. The server (`--auth hub`) reads the hub's keys (`/.well-known/rustcraft-hub`) at its
  start and the revoked certificates every hour. A join carries the certificate and a signature
  of the server's challenge and of the address the player dialed; the server checks them alone.
  Changing the password, recovering the account or suspending it revokes its certificates.
- **Starting a hosted world.** `POST /v1/realms/{id}/start`: the hub takes the lowest free slot
  (at most `--max-running` at a time), renews the world's realm token (only its hash is stored),
  and asks the agent to start `rustcraft-realm-<uuid>`, which publishes the UDP ports
  `base_port + 2n` (game) and `+ 1` (status). The client then asks the status port of the
  world until it answers (`network/hosted.rs`) and connects as to any server. The hub's
  `realms::monitor` probes it too (`realms::probe`) and moves the world through `starting`,
  `running`, `stopping`, `stopped` or `failed`, and stops it after 10 minutes without players.
- **The members of a hosted world.** The server of a world (`--realm <uuid>`, the token in
  `RUSTCRAFT_REALM_TOKEN`) reads `GET /v1/realms/{id}/config` at its start and every minute: the
  owner and the members decide its whitelist and its operators, so a world has no `ops.ron`.
  A refused token (the world was stopped or deleted) ends the server after it saves.
- **The official network.** Its lobbies and game instances are realms of kind `lobby` and `game`
  (`realms.kind`), without an owner, run by `apps/hub/src/network/` on a budget of their own
  (`--network-max-running`). `GET /v1/network`, on a session, answers the running lobby with the
  fewest players (`{lobby: {host, port}}`), or `{lobby: "starting"}` while one starts, which it
  does when none runs or all are full; and the games being played. Their config is `public`:
  no whitelist, the hub's admins as operators. The agent runs them with the profile of their kind
  (`[profiles.lobby]`, `[profiles.game]`), `--network-pack <pack> --ephemeral --world-type void`
  and a tmpfs for a game folder. The server's image (`ops/docker/Dockerfile`) carries the network packs,
  their mods built and without their sources, in `/usr/local/share/rustcraft/network/`, beside
  the `content/` of its `--assets-folder-path`, where `--network-pack` looks for them; the
  deployment is `apps/hub/README.md`, "Official network".
  Its servers call `/v1/network/{queue,lobby,phase,results}` with their realm token: the queue
  sends a player to the waiting game instance with the most players but full ones, or starts one;
  the results of a round, taken once per start of an instance, credit coins and records in
  `network_profiles` and `network_stats`, which `GET /v1/network/profile` shows. The games and
  their coins are a catalogue, `apps/hub/network.example.toml` (`--network-config`).
  The config of each of their starts holds a netcode private key, and each place the hub gives
  a connect token for the account (the authenticated transport, [Network](network.md)).
  Moderation (`apps/hub/src/network/moderation.rs`): the config of a public realm lists the accounts
  muted (`network_mutes`), whose chat its server refuses (`Permissions::is_muted`, read again
  every minute), and `/report <player> <reason>` goes to `POST /v1/network/reports` from a thread
  (`network/realm.rs`), into `network_reports`; the web admin's Network page lists the instances,
  the reports and the mutes. Every server takes 5 chat messages in 10 s from a player at most
  (`ChatRate`, `crates/client/src/solo/network/broadcast_chat.rs`).
  Groups (`apps/hub/src/network/parties.rs`): each server of the network tells
  `PUT /v1/network/parties` every 2 s who is connected (`crates/client/src/solo/network/party.rs`), and hands
  its players what the hub answers (their group, its notices, where their leader took them);
  `/party` goes to `POST /v1/network/parties/command` from a thread. The queue of a group's
  leader places the whole group in one instance (`docs/play/features.md`, "Groups"). The Game Night of
  a group (`apps/hub/src/network/nights.rs`) moves on with the same poll, which places the group in
  its next game and tells each member the standings (`docs/play/features.md`, "Game Night").

`maintenance` runs the hourly and daily chores (old sign-ups and sessions, names of deleted
accounts, archiving and purging worlds). The deployment (`apps/hub/compose.yaml`, `ops/systemd`): Compose
with Postgres, the hub on `127.0.0.1:8080` behind Caddy, the agent with no network, and the worlds on
a Docker network of their own whose published UDP ports a `DOCKER-USER` rule is the only way in to.
