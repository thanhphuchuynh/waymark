# Waymark sync server (self-hosted): design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup canvas, board ServerSync ("Waymark for iPhone and the sync server" row), approved 2026-12-22.

## Intent and why

The user syncs their Macs with Syncthing, which has no real iPhone support, and wants their own devices, iPhone included, to sync through a server they host on a rented machine open to the internet, signing in with one password. Self-hosted first; the same server could later back a hosted service, but that is not this design. Folder sync (iCloud, Syncthing, any folder) stays for anyone who wants it.

## Goals

1. `waymark-server`: one Rust program (Docker image and plain binary) that stores a user's encrypted sync files, signs devices in, and tells devices about changes at once.
2. End-to-end encryption kept: the server stores only what the sync folder holds today (sealed change files, snapshots, images, `vault.json`) and never sees a password or a key that can decrypt.
3. One password per user: it signs in and unlocks the notes.
4. Clients (Mac app, Tauri app, iPhone app) sync with a server as an alternative to a folder; moving a vault from folder to server is one step.
5. Safe on the open internet: HTTPS, slow password hashing, login rate limits, revocable per-device tokens, no account sign-up from apps.

## Non-goals

- A hosted service: billing, sign-up, email, password reset by email, abuse handling, multi-region.
- Sharing notes between users, web access to notes, server-side search.
- Admin web UI (a CLI is enough).
- Passkeys or two-factor sign-in (later).

## Anti-goals

- The server must never be able to read notes, titles, tags, notebook names or images, even with full access to its disk and memory, as long as the password is not guessable. Threat model: an active, compromised server, not only a disk thief. A server that sees `auth_key` can try passwords offline at the client's Argon2 cost, so passwords must be at least 12 characters and the app shows a strength hint.
- Known leaks (stated, not prevented): device count and creation times, change sizes and timing, image counts and sizes. The server can withhold files or replay old ones; clients detect a `vault.json` rollback (below) but not withheld change files.
- A stolen device token must not reveal the password, change it, or replace `vault.json`.
- No data loss on server restart, crash or full disk (writes are atomic; a failed write is reported to the client, which retries).

## Constraints

- Today's sync (`crates/core/src/sync.rs`) works against a `Folder` with `write`, `read`, `remove`, `list(dir)` (names ending `.bin`), `devices()` and the relative paths `vault.json`, `devices/<id>/<seq>.bin`, `devices/<id>/state`, `snapshots/…`, `images/…`. Writes are temp-then-rename.
- `vault.json` (`VaultFile`): Argon2id params and salt, the master key wrapped by the passphrase and by the recovery key. The device id and sync state live in `sync.json` (never synced).
- Runtime (`crates/runtime`) runs sync rounds on a timer; Keychain storage through `keyring`.
- Rust for the server too (shares `crates/core` types where useful); Docker image built in CI to `ghcr.io/waymark-notes/server` once the GitHub org exists.

## Approaches

1. **A small Waymark server behind the sync storage interface (picked).** The core's `Folder` becomes a trait (`SyncStore`) with a folder implementation (today's code) and a server implementation (HTTP). The server is an authenticated, per-user blob store with change notifications. All merging stays on devices. Cost: a new program to build and secure.
2. **WebDAV / S3 storage instead of a server.** No server code, but polling instead of push, someone else's logins, nothing to grow into a Waymark account. Rejected by the user.
3. **A server that merges notes.** Needs plaintext. Rejected.

## Design

### Keys: one password

- Account creation and moving a vault to the server use the same derivation. From the password and a per-user random salt (stored on the server, sent before login), Argon2id (the vault's `KdfParams`, default 64 MiB, t=3) gives 64 bytes, split by HKDF into:
  - `auth_key` (32 bytes): sent to the server at login instead of the password. The server stores an Argon2id hash of `auth_key` (its own salt and params) and compares.
  - `wrap_key` (32 bytes): never leaves the device; wraps the master key in `vault.json` (`by_passphrase` now means "by account password"). The recovery-key wrap is unchanged.
- `GET /v1/prelogin?user=<name>` returns the salt and params from the user's `vault.json` (one salt, `vault.json` is authoritative). For unknown users and users still waiting for their setup code it returns a stable fake salt (HMAC of the name with a server secret) and exactly the default params, so names can't be probed.
- Params floor: the client refuses params below the defaults (64 MiB, t=3) from prelogin or `vault.json`, so a malicious server can't make `auth_key` cheap to guess.
- Format: server vaults use `vault.json` version 2 (64-byte Argon2 output + HKDF as above, plus `verifier` = HMAC(master key, "waymark verifier") and a `generation` counter). `unlock` checks `version` and says "update Waymark" for unknown versions. Folder vaults stay version 1; moving to the server writes version 2. Clients remember the highest `generation` they have seen and refuse an older `vault.json` (rollback).
- The server hashes `auth_key` with a cheap hash (SHA-256 with a per-user salt; `auth_key` is already stretched by the client), compares in constant time, and uses a dummy hash for unknown users so timing doesn't reveal names.
- **Change password** (in the app, signed in): derive new keys, rewrap the master key, and call `POST /v1/password` with the old `auth_key`, the new `auth_key`, the new salt and the new `vault.json` (generation + 1) in one request; the server swaps them atomically. Device tokens stay valid; other devices keep the master key in their Keychain and need no sign-in. The dialog offers "Also sign out my other devices" for a compromised password. `vault.json` can only be written through `/password` (and the first upload on setup); `PUT /blob/vault.json` is refused.
- **Forgot password:** the app unlocks the master key with the recovery key, then sets a new password with `POST /v1/password/reset`, which needs both a proof of the master key (`reset_proof` = HMAC(master key, "waymark reset v2"), never stored in vault.json; the server keeps only its hash from setup) and either a signed-in device token or an admin one-time code (`waymark-server reset-login <user>`). A stolen token alone can't reset. The recovery wrap must stay the same (the server compares it). The server can never recover notes.

### Server

- Rust, `axum` + `tokio`; storage: blobs as files under `/data/users/<user id>/<path>` (temp then rename, fsync), metadata in SQLite (`/data/waymark.db`: users, salts, auth hashes, device tokens (hashed), rate-limit counters, a per-user change counter).
- HTTPS: with `WAYMARK_DOMAIN` set, it gets and renews a Let's Encrypt certificate itself (TLS-ALPN, `rustls-acme`), listening on 443 (and 80 for redirects). Without it, plain HTTP on `WAYMARK_PORT` for running behind Caddy/nginx; it then refuses to start unless `WAYMARK_BEHIND_PROXY=1` is set, so it isn't exposed over plain HTTP by mistake.
- API (JSON except blob bodies; all under `/v1`, bearer token except prelogin and login):
  - `GET /prelogin?user=` → `{salt, kdf}`.
  - `POST /setup {user, code, salt, kdf, auth_key, verifier, reset_proof, vault_json, device_name, sync_device_id}` → `{token}`: first device, with the admin's setup code; the server stores only SHA-256(`reset_proof`).
  - `POST /login {user, auth_key, device_name, sync_device_id}` → `{token}`. The sync device id (the UUID from `sync.json`) is the device's identity on the server; one token per device id. Token: 32 random bytes, stored as SHA-256, no expiry, revocable.
  - `GET /blob/<path>`, `PUT /blob/<path>` (streamed to a temp file, max `WAYMARK_MAX_FILE_MB`, default 512), `DELETE /blob/<path>`; `GET /list/<dir>` → names; `GET /devices-dirs` → ids under `devices/`. Allowed shapes only: `vault.json` (read-only here), `devices/<id>/<seq>.bin`, `devices/<id>/state`, `snapshots/<id>-<seq>.bin`, `blobs/<hash>.bin`.
  - A token may write and delete only its own `devices/<own id>/…` and `snapshots/<own id>-…`; `blobs/` is shared (write-once: a PUT to an existing blob is a no-op). Reads are allowed for all of the user's files.
  - `GET /events` (WebSocket): the server sends `{changed: [paths], counter}` after any other device's writes; on connect the client sends its last counter and gets what it missed or a "resync" hint.
  - `GET /devices`, `DELETE /devices/<id>`: revokes that device's token (401 from then on) and deletes its `devices/<id>/` folder and snapshots on the server, the same as Forget device today.
  - `POST /password` (above); `POST /password/reset {user, reset_proof, code?, new_auth_key, new_salt, new_kdf, vault_json}` (above).
  - `POST /password/reset/vault {user, code}` → `{vault_json}`: for a forgot-password reset on a device with no token, the user's `vault.json` given an unexpired admin `reset-login` code (not used up; a wrong code counts as a failed sign-in, 403 with one generic answer, unknown users take the same path).
- Limits: login 5 failures per user+IP, then 1 min wait, doubling to 1 h; 20 failures per IP per hour across users; 50 failures per user per day across all IPs (then logins for that user need the admin's `reset-login` code or a wait of 24 h). Per-user storage quota (`WAYMARK_QUOTA_GB`, default none). JSON bodies capped at 64 KB.
- Client IP: the socket address, unless `WAYMARK_TRUSTED_PROXY` names the proxy's address, in which case the last `X-Forwarded-For` hop added by that proxy. In proxy mode the server binds to 127.0.0.1 by default (`WAYMARK_BIND` to change it, e.g. for a Docker network).
- CLI (`waymark-server <cmd>`, run inside the container): `serve` (default), `add-user <name>` (prompts for nothing: it creates the user with a one-time setup code; the first device signs in with that code and sets the password, so the admin never types the user's password), `list-users`, `remove-user <name>` (deletes their data after confirmation), `reset-login <name>`, `revoke-devices <name>`.
- Logs: requests without bodies or tokens; no paths beyond the top folder (`devices`, `images`) so file names don't leak timing detail.
- Backups: the `/data` folder is everything; README explains copying it.

### Clients

- Core: `Folder` becomes the trait `SyncStore` (`write`, `read`, `remove`, `list`, `devices`, `remove_device`), every method returning `Result`, and `read` distinguishing `NotFound` from other errors. `sync.rs` stops the round on any non-NotFound error (no pruning, no image re-upload on a failed list). `FolderStore` keeps today's file behaviour; `ServerStore` implements it over HTTPS (`ureq` with rustls) with retries.
- Runtime: a `SyncTarget` of `Folder(path)` or `Server{url, user}`; the server target keeps the WebSocket open while the app runs and starts a round when it hears of a change (plus the 30 s timer as a fallback). Device token and master key stored in the Keychain (account: server URL + user).
- Settings › Sync: **Folder** / **Waymark server** (mockup). Sign-in fields: server, username, password. First sign-in on a new account (setup code) also asks for the setup code.
- **Moving a vault to the server:** signed in on a device that already syncs by folder (or has never synced), Waymark derives keys from the new password, rewraps the master key (keeping the recovery key), uploads `vault.json` (version 2), then uploads its own unpruned change files and a forced snapshot (new: `write_snapshot` on demand, not only every 50th file) and switches its target. Every other device does the same when it signs in and switches: it first runs one last folder round, then uploads its own unpruned change files and a forced snapshot. The folder is left untouched.
- **Signing in with local notes into an existing account** (e.g. iPhone "Start writing", later "Sign in"): the local notes are merged into the account as notes (re-sealed under the account's master key on upload; notebooks with the same name are merged, others added). The local vault's own key is dropped.
- **Joining:** a new device signs in, downloads `vault.json`, unwraps the master key with `wrap_key`, and syncs as a new device.
- Devices list: from `GET /devices` merged with the sync `devices/<id>/state` names; Sign Out revokes.
- Agents: unchanged. `waymark-mcp` talks to the running app or opens the vault on disk; it doesn't sync itself.

## Calls made after the builder check

- Forgot-password reset needs proof of the master key plus a device token or an admin code; `vault.json` is only writable through the password calls; version 2 with a generation counter against rollback.
- Threat model is an active server: client-side params floor, 12-character minimum password, leaks listed.
- The sync device id is the server's device identity; tokens may write only their own files; revoking a device deletes its files.
- Every device uploads its own unpruned files and a forced snapshot when it switches to the server.
- Uploads are streamed with a 512 MB default per-file cap instead of 25 MB.
- Folder vaults keep the old key format; only server vaults use the new one.
- Local notes signing into an existing account are merged in.
- Proxy mode: trusted proxy address for client IPs, loopback bind by default.
- Cheap server-side hash of `auth_key` (already stretched by the client) to avoid memory exhaustion.

## Left to the builder

Crate layout for the server, SQLite schema, exact HKDF labels, WebSocket message framing, retry and backoff values, Docker image details, and tests (the server is tested in-process; `ServerStore` is tested against a real server on a random port; the existing sync tests run against both stores).
