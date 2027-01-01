# Installation

Kalibri runs as three containers (the app, PostgreSQL and the nightly encrypted backup) with Docker Compose, on amd64
and arm64: a PC, a small ARM board or a NAS with Docker will do.

The images are published on GitHub's container registry: `ghcr.io/madotha/kalibri` (the app) and
`ghcr.io/madotha/kalibri-backup` (the backup), each for amd64 and arm64. `compose.yaml` names both; Docker picks the
right architecture by itself.

## Before you start: encrypt the disk

Kalibri keeps a list of weapons, ammunition and who took part in which event. Serial numbers and private notes are
encrypted by the app itself, but everything else (what you own, stock, prices, sessions) is in the database in clear,
so that it can be summed and sorted. Someone who takes the server, or only its disk, can read all of it unless the disk
is encrypted.

**Put the folder with `compose.yaml` on an encrypted disk or volume** (for example LUKS on Linux, FileVault on macOS,
BitLocker on Windows, or the encrypted volumes of your NAS). Without disk encryption a stolen server gives away the
whole inventory.

## Install

All you need is Docker with Compose and one file. In an empty folder:

```
mkdir kalibri && cd kalibri
curl -fsSLO https://github.com/madotha/kalibri/releases/latest/download/compose.yaml
docker compose up -d
docker compose logs app | grep "KALIBRI FIRST RUN"     # the password of the first admin
```

Open <http://localhost:8080> and sign in as `admin` with that password; you choose a new one right away. On a server
without a browser, forward the port first: `ssh -L 8080:localhost:8080 <server>`.

No settings file is needed: the database password, `SECRET_KEY`, the key file of the encrypted fields
(`secrets/data_key`) and the key pair for the backups are generated at the first start. The app answers on `127.0.0.1:8080` only, so nothing is reachable from other machines until you decide
otherwise (see [Reach it from other devices](#reach-it-from-other-devices)).

**Then store the recovery kit:** after the password and the second factor, the first-run wizard gives you the
recovery kit, one file with the private key of the backups (the first encrypted backup is already written, and only
this key opens it) and the recovery key of the encrypted fields. Keep it in your password manager or on paper, confirm
that in the wizard, and then delete the backup key from the server: `sudo rm secrets/backup_identity`
([Backups](Backups.md#the-recovery-kit)).

### Try it at an IP address, without HTTPS

In a private network Kalibri also works at the server's IP address. Create a file `.env` next to `compose.yaml` with
the address of your server (here `192.168.10.20`), then run `docker compose up -d`:

```
PUBLIC_URL=http://192.168.10.20:8080
KALIBRI_BIND=192.168.10.20
```

Open exactly that address. It works for private addresses only (`10.x.x.x`, `172.16.x.x` to `172.31.x.x`,
`192.168.x.x`, IPv6 `fd..` in brackets such as `http://[fd12:3456::20]:8080`), not for names. Know what you give up:

- Passwords, codes and everything else cross the network unencrypted. Do not open the port to the internet, and do
  not use a password you have elsewhere.
- Other apps on the same IP address, on any port, get Kalibri's sign-in cookie from the browser and can also replace
  it. Use it only beside apps you trust.
- Browsers allow no installed app and no offline use without HTTPS, and no copying or sharing from the page; copy
  invitation links and recovery codes by hand. An icon on the Home Screen is at most a shortcut: it neither opens
  without a connection nor offers updates.
- Single sign-on is not possible (the app does not start with `OIDC_*` set), and Kalibri believes no proxy:
  `TRUSTED_PROXIES` has no effect.

The log says so at every start, and the administration shows it too. When you move to HTTPS later, change
`PUBLIC_URL` (and `KALIBRI_BIND`, see below); the data stays and everybody signs in once more.

If the sign-in page says "Kalibri is not set up for this address", the address in the browser is not exactly
`PUBLIC_URL` (another name, port or IP address, or `https://` instead of `http://`).

## Forgotten name or password

Whoever controls the server can help from the folder with `compose.yaml`:

```
docker compose exec app /app/kalibri admin list-users               # every account: name, role, sign-in methods
docker compose exec app /app/kalibri admin reset-password <user>    # a new password, shown once
docker compose exec app /app/kalibri admin reset-totp <user>        # remove a lost second factor
docker compose exec app /app/kalibri admin key-status               # the data key and the recovery kit
docker compose exec app /app/kalibri admin help                     # all commands
```

## What is stored where

Everything the install keeps is in three folders next to `compose.yaml`:

| Folder | What | Back it up? |
|---|---|---|
| `postgres/` | The database | Through the dumps in `backup/` |
| `backup/` | The nightly dumps, encrypted ([Backups](Backups.md)) | **Copy it to another machine** |
| `secrets/` | `db_password`, `secret_key`, `data_key`, the backup key pair (`backup_identity`, `backup_recipient`), generated unless set in `.env` | `secret_key` and `data_key` **together with the dumps**; the private key `backup_identity` **away from them** (in the recovery kit), then delete it here |

The folders belong to the containers' users (PostgreSQL and the backup: 70, the app: 65532); read them with `sudo`.

`secret_key` protects the second factor (the secrets of authenticator apps and the recovery codes) in the database.
Without it no such code works any more, and every user has to set up the second factor again.

`data_key` opens the encrypted fields (serial numbers, private notes, lenders and buyers). Without it they stay
unreadable until the recovery key of the recovery kit opens them again; the rest of the data is not affected
([Backups](Backups.md#the-recovery-kit)).

## Settings

Put a `.env` next to `compose.yaml`; the example explains every setting, grouped from "just try it" to a full setup:

```
curl -fsSL -o .env https://github.com/madotha/kalibri/releases/latest/download/env.example
# edit .env, then:
docker compose up -d
```

`PUBLIC_URL` must be exactly the address people type: here `https://`, the host, the port if it is not 443, no path.
Kalibri cannot run below a path such as `https://example.com/kalibri`.

## Reach it from other devices

Kalibri speaks plain HTTP and does not handle certificates. Choose one of these:

| Shape | How | What it exposes |
|---|---|---|
| Local only (default) | Nothing to do: the port is on `127.0.0.1` | Nothing; only this machine |
| Try it at home, without HTTPS | `PUBLIC_URL` and `KALIBRI_BIND` with the server's private IP address, see [above](#try-it-at-an-ip-address-without-https) | The sign-in page, unencrypted, to every device at home |
| Home network | A reverse proxy with HTTPS and a certificate for a name in your network ([below](#https-for-a-name-in-your-network)), `PUBLIC_URL` set to that address | The sign-in page, to every device at home |
| VPN | As the home network; the phone reaches it through a VPN ([below](#from-outside-only-through-a-vpn)) | The same, plus to whoever is in the VPN |
| Internet | A reverse proxy with HTTPS, `PUBLIC_URL` set, the second factor required (the default) | The sign-in page, to everyone. Only if you really need it |

The phone needs HTTPS to install Kalibri as an app. With it: on an iPhone open the address in Safari, then Share and
"Add to Home Screen"; on Android open it in Chrome, then "Install app" in the menu. In the installed app, pull the page
down to load it again; after an update of the server it offers "Reload".

The proxy must pass the client's address in `X-Forwarded-For`; Kalibri uses it for its limits on sign-in attempts and
believes it only from the addresses in `TRUSTED_PROXIES`.

| Where the proxy runs | What to set |
|---|---|
| On the same host | Nothing: the app listens on `127.0.0.1:8080`. Another port: `KALIBRI_PORT` |
| In a container on the same host | Nothing in `.env`: connect the proxy's container to the network `kalibri_web`; the app is `app:8080` there |
| On another machine | `KALIBRI_BIND` to an address of this host on a private network, and `TRUSTED_PROXIES` to the proxy's address |

The default of `TRUSTED_PROXIES` is the subnet of the network `kalibri_web`, which fits the first two.

Caddy sets the header by itself:

```
kalibri.example.com {
	reverse_proxy 127.0.0.1:8080
}
```

nginx needs it spelled out:

```
location / {
	proxy_pass http://127.0.0.1:8080;
	proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
}
```

To check the way through the proxy: `curl https://kalibri.example.com/api/v1/health` answers `{"status":"ok"}`.

### HTTPS for a name in your network

Pick a name and let your router or local DNS point it at the server; `kalibri.home.arpa` is a name reserved for home
networks. A certificate for it comes from your own certificate authority, for example the one Caddy makes itself:

```
kalibri.home.arpa {
	tls internal
	reverse_proxy 127.0.0.1:8080
}
```

Each device has to trust that authority once: copy Caddy's root certificate (`pki/authorities/local/root.crt` in
Caddy's data folder) to the device and install it; on an iPhone also switch it on under Settings → General → About →
Certificate Trust Settings. Then set `PUBLIC_URL=https://kalibri.home.arpa`. If you own a domain, a certificate from a
public authority through a DNS check works too, and nothing needs to be installed on the devices.

### From outside, only through a VPN

To log a session at the range without opening Kalibri to the internet, connect the phone to your home network with a
VPN (WireGuard, or the VPN many home routers have built in). Nothing changes in Kalibri: the phone opens the same
address as at home.

- Only the VPN's own port is open to the internet, never Kalibri's port or the proxy's.
- The name in `PUBLIC_URL` must resolve through the VPN too: let the VPN use your home DNS.
- Plain HTTP stays plain HTTP for the browser even inside a VPN (no installed app). Kalibri also accepts only private
  addresses for it, not those from `100.64.x.x` to `100.127.x.x` that some VPN services hand out. Use HTTPS.
- Without reception or a connection, type the session at home: the app has no offline booking.

### From the internet

Only if you must. A reverse proxy with HTTPS and a public name, `PUBLIC_URL` set to it, the second factor left
required. Kalibri limits sign-in attempts per address; check that the proxy passes the client's address (above).

## Single sign-on

Optional, with an OpenID Connect provider you already run. Register `<PUBLIC_URL>/api/v1/auth/oidc/callback` as the
redirect URI there, then set in `.env`:

```
OIDC_ISSUER=https://id.example.com
OIDC_CLIENT_ID=kalibri
OIDC_CLIENT_SECRET=...
OIDC_NAME=Example ID
```

All of the first three must be set. The provider signs nobody up: accounts still come from invitations, and an existing
account connects its identity under start page → Sicherheit. The provider is then responsible for the second factor of
those sign-ins. It needs HTTPS (not available at a private address over plain HTTP).

## Networks

`compose.yaml` gives its two networks fixed private ranges, so Docker never picks one that overlaps your home network:
`web` (where the proxy reaches the app) and `internal` (the database; no way out). When one of them clashes with a
network on your host, set `KALIBRI_SUBNET` or `KALIBRI_INTERNAL_SUBNET` in `.env` to another free private range.

## Your own changes to compose.yaml

Leave `compose.yaml` as it is, so you can replace it with the one of a newer release. Put changes, such as another
network for your proxy, into a file `compose.override.yaml` next to it, which Docker Compose reads by itself.

## Build the images yourself

From a clone of the repository:

```
docker build -f deploy/docker/Dockerfile -t kalibri:local .
docker build -f deploy/docker/backup.Dockerfile -t kalibri-backup:local deploy/docker
```

Set `KALIBRI_IMAGE=kalibri:local` and `KALIBRI_BACKUP_IMAGE=kalibri-backup:local` in `.env` and start it as above. The clone's `deploy/compose.yaml` and
`deploy/.env.example` are the same files as `compose.yaml` and `env.example` of a release.

## How the containers are secured

They run with a read-only root file system, without capabilities and without a way to gain privileges, with memory and
process limits, and not as root. The app's image has no shell. The database and the backup are not published, and
their network has no way out. The app stores nothing on disk but the generated `secret_key` and `data_key`; the backup writes
only to `backup/`, and only encrypted dumps. It cannot read `secret_key`, `data_key` or the private backup key.

## Backups

See [Backups](Backups.md): what is saved and when, keeping the key, copying the dumps elsewhere, and the restore.

## Update

See [Updates](Updates.md).

## Remove it

`docker compose down` stops and removes the containers; the folders stay. Delete them only when you no longer need the
data.
