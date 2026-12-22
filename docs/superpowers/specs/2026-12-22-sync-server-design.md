# Waymark sync server (self-hosted): design

Status: draft, awaiting approval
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

- The server must never be able to read notes, titles, tags, notebook names or images, even with full access to its disk and memory.
- A stolen device token must not reveal the password or let anyone change it.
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
- `GET /v1/prelogin?user=<name>` returns the user's salt and params. For unknown users it returns a stable fake salt (HMAC of the name with a server secret) so names can't be probed.
- **Change password** (in the app, signed in): derive new keys, rewrap the master key, and call `POST /v1/password` with the old `auth_key`, the new `auth_key`, the new salt and the new `vault.json` in one request; the server swaps them atomically and keeps device tokens valid. Other devices unlock with the new password next time they need to (they keep the master key in their Keychain meanwhile).
- **Forgot password:** the app unlocks with the recovery key, then sets a new password through the same call, authenticated by a device token that is still signed in, or by an admin reset (`waymark-server reset-login <user>`, which issues a one-time code shown in the terminal) if none is. The server can never recover notes.

### Server

- Rust, `axum` + `tokio`; storage: blobs as files under `/data/users/<user id>/<path>` (temp then rename, fsync), metadata in SQLite (`/data/waymark.db`: users, salts, auth hashes, device tokens (hashed), rate-limit counters, a per-user change counter).
- HTTPS: with `WAYMARK_DOMAIN` set, it gets and renews a Let's Encrypt certificate itself (TLS-ALPN, `rustls-acme`), listening on 443 (and 80 for redirects). Without it, plain HTTP on `WAYMARK_PORT` for running behind Caddy/nginx; it then refuses to start unless `WAYMARK_BEHIND_PROXY=1` is set, so it isn't exposed over plain HTTP by mistake.
- API (JSON except blob bodies; all under `/v1`, bearer token except prelogin and login):
  - `GET /prelogin?user=` → `{salt, kdf}`.
  - `POST /login {user, auth_key, device_name}` → `{token, device_id}`. Token: 32 random bytes, stored hashed, no expiry, revocable.
  - `GET /blob/<path>`, `PUT /blob/<path>` (body, max 25 MB), `DELETE /blob/<path>`; `GET /list/<dir>` → names; `GET /devices-dirs` → ids under `devices/`. Paths are validated (the same relative shapes the folder uses; no `..`).
  - `GET /events` (WebSocket): the server sends `{changed: [paths], counter}` after any other device's writes; on connect the client sends its last counter and gets what it missed or a "resync" hint.
  - `GET /devices`, `DELETE /devices/<id>` (revoke a token: that device gets 401 from then on).
  - `POST /password` (above).
- Limits: login 5 failures per user+IP, then 1 min wait, doubling to 1 h; 20 failures per IP per hour across users. Per-user storage quota (`WAYMARK_QUOTA_GB`, default none). Request bodies capped.
- CLI (`waymark-server <cmd>`, run inside the container): `serve` (default), `add-user <name>` (prompts for nothing: it creates the user with a one-time setup code; the first device signs in with that code and sets the password, so the admin never types the user's password), `list-users`, `remove-user <name>` (deletes their data after confirmation), `reset-login <name>`, `revoke-devices <name>`.
- Logs: requests without bodies or tokens; no paths beyond the top folder (`devices`, `images`) so file names don't leak timing detail.
- Backups: the `/data` folder is everything; README explains copying it.

### Clients

- Core: `Folder` becomes the trait `SyncStore` (`write`, `read`, `remove`, `list`, `devices`); `FolderStore` is today's code unchanged; `ServerStore` implements it over HTTPS (`ureq` with rustls) with retries; reads of a missing blob return "not found" as a missing file does today.
- Runtime: a `SyncTarget` of `Folder(path)` or `Server{url, user}`; the server target keeps the WebSocket open while the app runs and starts a round when it hears of a change (plus the 30 s timer as a fallback). Device token and master key stored in the Keychain (account: server URL + user).
- Settings › Sync: **Folder** / **Waymark server** (mockup). Sign-in fields: server, username, password. First sign-in on a new account (setup code) also asks for the setup code.
- **Moving a vault to the server:** signed in on a device that already syncs by folder (or has never synced), Waymark derives keys from the new password, rewraps the master key (keeping the recovery key), uploads `vault.json`, then runs a full round (snapshots and its own change files) and switches its target. Other devices then sign in and switch; their next round reads the server. The folder is left untouched.
- **Joining:** a new device signs in, downloads `vault.json`, unwraps the master key with `wrap_key`, and syncs as a new device.
- Devices list: from `GET /devices` merged with the sync `devices/<id>/state` names; Sign Out revokes.
- Agents: `waymark-mcp` uses the same target as the app (it reads the runtime's sync config).

## Left to the builder

Crate layout for the server, SQLite schema, exact HKDF labels, WebSocket message framing, retry and backoff values, Docker image details, and tests (the server is tested in-process; `ServerStore` is tested against a real server on a random port; the existing sync tests run against both stores).
