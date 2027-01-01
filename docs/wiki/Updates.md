# Updates

What changed is in the [changelog](https://github.com/madotha/kalibri/blob/main/CHANGELOG.md) and in the
[release notes](https://github.com/madotha/kalibri/releases).

## Update

In the folder with `compose.yaml`:

```
docker compose pull && docker compose up -d
```

The app updates its database by itself when it starts. Your `.env` and the folders `postgres/`, `secrets/` and
`backup/` stay as they are. A dump right before is a good idea:

```
docker compose exec backup kalibri-backup now
```

See [Backups](Backups.md) for the restore.

If you built the image yourself (`KALIBRI_IMAGE=kalibri:local`), there is nothing to pull: build it again from the
updated clone, then run `docker compose up -d`.

## Coming from an older 0.x release

Update straight to the newest release, there is no need to go through those in between: the app applies all pending
database changes in order when it starts. Replace `compose.yaml` as [below](#update-composeyaml-too), and compare your
`.env` with the `env.example` of the release.

| From | Also do this |
|---|---|
| 0.1.0, 0.1.1 or 0.1.2 | At its first start the new version makes `secrets/data_key`: add it to the copies you keep with the dumps. Make the recovery kit (start page → Sicherheit, as an admin), store it away from the server, then remove `secrets/backup_identity` if it is still there ([Backups](Backups.md#the-recovery-kit)). Before 0.1.2, `check` and `restore` refused all but very small dumps: restore with the new backup image; the old dumps are fine |
| 0.2.0, 0.3.0 | Nothing |

## Check an update on your own data

Every release is checked with invented data. Before a big update (1.0.0, say) you can also check it on a copy of
**your** data, on your own computer, without touching the server: `./dev migrate-check` of the repository restores one
of your dumps into a throwaway database, starts the new version on it, which updates the database as it would on the
server, and checks that no rows went missing, every rule of the database holds and each account still has its
inventory. It prints no row and no value, opens no encrypted field (it does not have your key file) and removes
everything at the end. It needs Docker and a clone of the repository at the version to check:

```
git clone https://github.com/madotha/kalibri.git && cd kalibri
git checkout v1.0.0            # the version you want to update to
sudo cp /path/to/compose-folder/backup/daily/kalibri-YYYY-MM-DD.dump.age ~/kalibri-check.dump.age
sudo chown "$USER" ~/kalibri-check.dump.age
./dev migrate-check ~/kalibri-check.dump.age < recovery-kit-kalibri-YYYY-MM-DD.txt
```

The recovery kit (or `kalibri-backup-key.txt`) is read on standard input and kept in memory only. The first run builds
the images of that version, which takes a while; `./dev migrate-check <dump> ghcr.io/madotha/kalibri:1.0.0
ghcr.io/madotha/kalibri-backup:1.0.0` uses the released images instead. It ends with `migrate-check: passed`; on
`FAILED`, do not update, and [report it](https://github.com/madotha/kalibri/issues) with the lines marked `FAIL` (they
name tables, never values). Delete the copy of the dump afterwards.

## Update compose.yaml too

`docker compose pull` brings a new app, not a new `compose.yaml`. That file is part of the release as well: new
settings work only when it passes them on, and it names the PostgreSQL version. Now and then, and whenever the release
notes name a new setting, replace it before updating:

```
cp compose.yaml compose.yaml.old
curl -fsSLO https://github.com/madotha/kalibri/releases/latest/download/compose.yaml
```

Changes of your own belong into `compose.override.yaml`, see
[Installation](Installation.md#your-own-changes-to-composeyaml).

## Which version you get

- By default the image tag is `0`: the newest 0.x release. A release with a new major version, which may break
  something, never arrives with a plain pull.
- The images of the newest release are rebuilt every week when their base images (Debian distroless for the app,
  PostgreSQL for the backup) have security updates. Such a rebuild moves the tags `0.1`, `0` and `latest` and gets a
  tag of its own such as `0.1.0-20270105`; the tag `0.1.0` always stays the image of the release. With the default
  tag a plain pull brings these updates too; a full version in `KALIBRI_VERSION` does not.
- To update only on purpose, set `KALIBRI_VERSION` in `.env` to a full version such as `0.3.0`, and change it when you
  want to.

## Going back

Every release is checked against the one before it: the previous release also starts on the database that the new one
has updated. To go back one release, set the version and start again:

```
# in .env: KALIBRI_VERSION=0.3.0
docker compose up -d
```

Going back further is not checked; [restore a dump](Backups.md#restore-a-dump) from that time instead.
