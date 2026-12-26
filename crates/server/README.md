# Waymark sync server

A small server you run yourself so your Waymark devices can sync through it. It
stores your notes **encrypted**: it never gets your password or your keys, so it
can't read what it keeps (see [What the server can and can't see](#what-the-server-can-and-cant-see)).

Everything it keeps lives in one folder, `/data` in the container.

> **The image `ghcr.io/waymark-notes/server` doesn't exist yet.** It will be
> published once the Waymark project is. Until then, build it yourself from a
> checkout of this repository and the commands below work as written:
>
> ```sh
> docker build -f crates/server/Dockerfile -t ghcr.io/waymark-notes/server .
> ```

## Quick start (the server does its own HTTPS)

You need a machine with a public address, a domain name pointing at it (an `A`
or `AAAA` record for, say, `notes.example.com`), and ports 80 and 443 open to
the internet. Then:

```sh
docker run -d --name waymark -p 443:443 -p 80:80 -v waymark:/data -e WAYMARK_DOMAIN=notes.example.com ghcr.io/waymark-notes/server
docker exec -it waymark waymark-server add-user me
```

The first command starts the server. On its first start it gets a free HTTPS
certificate from Let's Encrypt by itself (and renews it later), which takes a
few seconds; it keeps the certificate in `/data/acme`. Port 80 only sends
browsers and apps on to `https://`.

The second command creates the user `me` and prints a **setup code**, valid for
7 days. In Waymark, open Settings › Sync › Waymark server and enter
`https://notes.example.com`, the user name, the setup code, and a new password
(at least 12 characters). You choose the password on your device; the admin
never sees it. If the connection breaks off, sign in again, also after a
restart: Waymark shows the account's recovery key until you say you saved it.

Add `--restart unless-stopped` to `docker run` if the server should come back
after a reboot.

## Behind a reverse proxy (Caddy, nginx, …)

If you already run a web server that handles HTTPS, leave `WAYMARK_DOMAIN` out
and let it forward to Waymark over plain HTTP on port 8080. The server refuses
to start without HTTPS unless you say `WAYMARK_BEHIND_PROXY=1`, so it is never
put on the internet unencrypted by mistake.

With Caddy on the same machine:

```sh
docker run -d --name waymark --restart unless-stopped \
  -p 127.0.0.1:8080:8080 -v waymark:/data \
  -e WAYMARK_BEHIND_PROXY=1 -e WAYMARK_BIND=0.0.0.0 \
  -e WAYMARK_TRUSTED_PROXY=172.17.0.1 \
  ghcr.io/waymark-notes/server
```

```
# Caddyfile
notes.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

- `-p 127.0.0.1:8080:8080` publishes the port to this machine only, not the internet.
- `WAYMARK_BIND=0.0.0.0` is needed inside a container. Run outside Docker, the
  server listens on `127.0.0.1` by default.
- `WAYMARK_TRUSTED_PROXY` is the address the server sees the proxy connecting
  from. For a proxy on the host talking to a container on Docker's default
  network that is usually `172.17.0.1` (check with
  `docker network inspect bridge`). Only for that address does the server
  believe the `X-Forwarded-For` header to learn the real client address.
  **If you leave it out, every client looks like the proxy**, so the login
  limits (5 failed tries, then a wait) count everyone together, and one
  person typing a wrong password can lock out the others for a while. The
  server prints a warning at startup when it isn't set.

Caddy passes on WebSockets (used for instant change notifications) without
extra settings. For nginx, forward the `Upgrade` and `Connection` headers on
`/v1/events`.

## Settings

| Variable | Default | What it does |
|---|---|---|
| `WAYMARK_DOMAIN` | — | Do HTTPS for this domain on ports 443 and 80. |
| `WAYMARK_BEHIND_PROXY` | `0` | `1`: plain HTTP for a reverse proxy. Only `1` or `0`. |
| `WAYMARK_PORT` | `8080` | Port for proxy mode. |
| `WAYMARK_BIND` | `127.0.0.1` (proxy mode), `0.0.0.0` (HTTPS) | Address to listen on. |
| `WAYMARK_TRUSTED_PROXY` | — | The proxy's address (see above). |
| `WAYMARK_MAX_FILE_MB` | `512` | Largest single file (an image, a change file). |
| `WAYMARK_QUOTA_GB` | none | Storage limit per user. |
| `WAYMARK_DATA_DIR` | `/data` | Where everything is kept. |

## Admin commands

Run them with `docker exec -it waymark waymark-server <command>`:

- `add-user <name>`: create a user and print their setup code.
- `list-users`: users, their device count, and whether they have set a password.
- `reset-login <name>`: a new setup code, for someone locked out after too many
  failed logins, or who forgot their password (the app also asks for their
  recovery key; nothing on the server can recover notes).
- `revoke-devices <name>`: sign out all of a user's devices (their synced
  notes stay on the server; each device signs in again to go on syncing).
- `remove-user <name>`: shows what would be deleted; add `--yes` to delete the
  user and all their files.

## Backups

The `/data` folder is everything: the database `waymark.db`, the encrypted
files under `users/`, and the certificate under `acme/`. In a backup the notes
stay encrypted, but the rest does not: `acme/` holds the server's TLS private
key and Let's Encrypt account key, and `waymark.db` holds user names, device
names and login records in plain form. **Keep backups private**, as you would
the server itself: someone with a copy could pose as your server until the
certificate expires, and see who uses it.

**Simplest: copy it while the server is stopped.**

```sh
docker stop waymark
docker run --rm -v waymark:/data -v "$PWD":/backup debian:bookworm-slim \
  tar czf /backup/waymark-$(date +%F).tar.gz -C /data .
docker start waymark
```

**Without stopping:** copy the database with SQLite's own backup command, then
the files. On the host, with `sqlite3` and `rsync` installed, and the volume at
Docker's usual place:

```sh
data=/var/lib/docker/volumes/waymark/_data
sqlite3 "$data/waymark.db" ".backup /backups/waymark/waymark.db"
rsync -a --exclude '.tmp/' "$data/users" "$data/acme" /backups/waymark/
```

Don't copy `waymark.db` with `cp` or `rsync` while the server runs: you may get
half a write. To restore, stop the server, put the files back into the volume,
and start it. Devices catch up by themselves.

If you use a folder instead of a Docker volume (`-v /srv/waymark:/data`), it
must belong to user id 10001, which the server runs as:
`sudo chown 10001 /srv/waymark`.

## Upgrading

Back up first, then replace the container; the data stays in the volume:

```sh
docker pull ghcr.io/waymark-notes/server
docker stop waymark && docker rm waymark
docker run -d --name waymark ...   # the same command as before
```

## What the server can and can't see

Notes are encrypted on your devices before they are uploaded, with a key that
comes from your password. The server only gets a value derived from the
password that lets it check a login; it can't turn that back into the password
or the key.

**It can't read** your notes, titles, tags, notebook names or images, even if
someone takes over the server completely (its disk and its memory), as long as
your password can't be guessed. That is why passwords must be at least 12
characters. Someone in control of the server could try passwords against it
offline, as slowly as your devices compute them, so a long password matters.

**It can see** (this is known, not hidden):

- how many devices each user has, and when they were added;
- when changes are made and how big they are;
- how many images there are and how big they are;
- user names, and the IP addresses that connect.

**What a bad server could do:** refuse to hand out files, or hand out old ones.
Your devices notice if it rolls back the account file (`vault.json`), but they
can't tell if it quietly withholds change files.

**A stolen device** (or its sign-in token) can't reveal the password, change
it, or replace the account file. Sign it out from another device
(Settings › Sync › devices) or with `revoke-devices`.

**Data safety:** every write goes to a temporary file first and only replaces
the old one when it is complete, so a restart, crash or full disk doesn't leave
half a file. A failed write is reported to the app, which tries again.

**Logs** show, for each request, the method, the result, how long it took, and
only the first part of the address (like `blob/devices` or `login`): never
passwords, tokens, file names, user names or what was sent.
