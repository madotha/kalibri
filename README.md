<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
  <img src="docs/logo-light.svg" alt="Kalibri logo" width="96" height="96">
</picture>

# Kalibri

</div>

Kalibri is a self-hosted web app for one private person's weapons, tools, ammunition and shooting sessions. It keeps the
inventory, books every round out of numbered ammunition boxes and splits the costs of a shooting event among those who
took part. It is quick on the phone and comfortable on the desktop, in German and English. Because such a list is
sensitive, the sensitive fields and the backups are to be encrypted and the app talks to no third party.

> **Status: in development** (0.x releases). Inventory, ammunition, shooting sessions, events with their settlements,
> statistics, import and export work. The [concept](concept/README.md) describes the app, the
> [build plan](concept/build-plan.md) the order it is built in.

<p align="center">
  <img src="docs/wiki/images/overview.png" width="260" alt="The start page with open tasks and the last sessions (demo data)">
  <img src="docs/wiki/images/session.png" width="260" alt="Logging a shooting session on the phone (demo data)">
</p>

## What it does

- Inventory of weapons, knives, tools and accessories, with serial numbers encrypted in the database.
- Ammunition in numbered boxes: every round is booked; stock, value and minimum stock per calibre.
- Shooting sessions, quick on the phone, as a keyboard table on the computer.
- Events with participants: costs split to the Rappen (CHF), a text for each person, who has paid.
- Statistics, spreadsheet import with undo, export to XLSX, CSV and JSON.
- Nightly encrypted backups, second factor, invitations, optional single sign-on.

## Install

All you need is Docker with Compose, on amd64 or arm64, and one file. Put it on an encrypted disk: the inventory is in
there.

```
mkdir kalibri && cd kalibri
curl -fsSLO https://github.com/madotha/kalibri/releases/latest/download/compose.yaml
docker compose up -d
docker compose logs app | grep "KALIBRI FIRST RUN"     # the password of the first admin
```

Open <http://localhost:8080> and sign in as `admin` with that password. The database password and `SECRET_KEY` are
generated at the first start; everything the install keeps is in folders next to `compose.yaml`.

**On a server?** Without settings, signing in works only at exactly `http://localhost:8080`, not at the server's
name or IP address. To try it at a private IP address, put these two lines with the server's own address into a
file `.env` next to `compose.yaml` and run `docker compose up -d` again:

```
PUBLIC_URL=http://192.168.10.20:8080
KALIBRI_BIND=192.168.10.20
```

That is for trying it at home: nothing is encrypted, and there is no installed app.
[What else to know](docs/wiki/Installation.md#try-it-at-an-ip-address-without-https).

- **Update:** `docker compose pull && docker compose up -d`, see [Updates](docs/wiki/Updates.md).
- **Other devices, HTTPS, VPN, settings:** [Installation](docs/wiki/Installation.md).
- **Backups and restore:** [Backups](docs/wiki/Backups.md).
- **What is stored and how it is protected:** [Privacy](docs/wiki/Privacy.md).
- **All guides:** [the wiki](docs/wiki/Home.md), also [on GitHub](https://github.com/madotha/kalibri/wiki).

Please never post real serial numbers, names or inventories in issues. Security problems: see
[SECURITY.md](SECURITY.md).

## Development

Everything runs in Docker through `./dev`; no Rust or Node.js is needed on the host. `./dev help` lists the commands:
`./dev check` and `./dev test` while working, `./dev ci` before a merge, `./dev pictures` to take the screenshots again
from the demo data. [CLAUDE.md](CLAUDE.md) and the [concept](concept/README.md) hold the rules.

## Licence

[AGPL-3.0-or-later](LICENSE). The name and the logo are excluded, see [NOTICE](NOTICE).
