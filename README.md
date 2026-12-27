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

> **Status: in development.** The app can be installed, but it holds no inventory yet: so far it has sign-in and user
> administration. The [concept](concept/README.md) describes what is being built, the [build plan](concept/build-plan.md)
> in which order.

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
generated at the first start; everything the install keeps is in folders next to `compose.yaml`. Until the first
release (0.1.0) is published, build the image from a clone first:
[Installation](docs/wiki/Installation.md#build-the-image-yourself).

- **Update:** `docker compose pull && docker compose up -d`, see [Updates](docs/wiki/Updates.md).
- **Other devices, HTTPS, settings:** [Installation](docs/wiki/Installation.md).

Please never post real serial numbers, names or inventories in issues. Security problems: see
[SECURITY.md](SECURITY.md).

## Licence

[AGPL-3.0-or-later](LICENSE). The name and the logo are excluded, see [NOTICE](NOTICE).
