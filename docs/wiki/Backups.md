# Backups

Kalibri saves an encrypted copy of its database every night in the folder `backup/` next to `compose.yaml`. Only a
private key opens these copies: Kalibri makes it at the first start, and you keep it away from the server, in a
password manager or on paper. Copy the folder `backup/` to another machine now and then; nobody can read it there
without the key, and without the key you cannot restore it either.

## What is saved, and when

The service `backup` of `compose.yaml` runs with the app; there is nothing to switch on. It writes a dump when it starts
and none from the last 24 hours exists, then every night at 03:00 UTC:

| File | What | Kept |
|---|---|---|
| `backup/daily/kalibri-YYYY-MM-DD.dump.age` | The dump of that day | The newest 30 (`BACKUP_KEEP_DAILY`) |
| `backup/monthly/kalibri-YYYY-MM.dump.age` | The first dump of each month | The newest 12 (`BACKUP_KEEP_MONTHLY`, `0`: none) |
| `backup/before-restore/…` | The state before a restore with `--replace` | Until you delete it |

Each dump is the whole database (`pg_dump`), encrypted with [age](https://age-encryption.org) while it is written: it
never exists in clear on a disk, not even for a moment. A dump that fails or is interrupted leaves nothing behind. The
files belong to the backup container's user (70) and only it can read them (mode `600`, the folder `700`); read and copy
them with `sudo`.

`docker compose logs backup` shows `backup: wrote ...` for every dump, or `backup: FAILED`. `docker compose ps` shows
the service as `unhealthy` when the last dump failed or the newest one is older than 26 hours.

Hour, numbers and folder: `BACKUP_HOUR` (UTC, 0 to 23), `BACKUP_KEEP_DAILY`, `BACKUP_KEEP_MONTHLY` and `BACKUP_PATH`
in `.env` (see `env.example`), then `docker compose up -d`. `BACKUP_PATH` may be a mounted share; it must be writable
by the user 70.

A dump right now (it replaces the one of the same day):

```
docker compose exec backup kalibri-backup now
```

## The key

At the first start `init` makes an age key pair in `secrets/`:

| File | What | Who can read it |
|---|---|---|
| `secrets/backup_recipient` | The public key. The dumps are encrypted to it | Everyone on the server (it is public) |
| `secrets/backup_identity` | The private key. **The only thing that opens the dumps** | The app (user 65532) and `sudo`; not the backup container |

The key pair is made once and never replaced. It is a post-quantum key (age's default), so a dump copied somewhere
today stays closed even to a future quantum computer.

### Keep the private key

1. Show it and store it away from the server, in your password manager or printed on paper:

   ```
   sudo cat secrets/backup_identity
   ```

   It is three lines; the one that matters starts with `AGE-SECRET-KEY-PQ-1`. Save all three as a file, for example
   `kalibri-backup-key.txt`, wherever you keep such things (not next to the copies of `backup/`).
2. Check that the saved key opens the newest dump (see [Check a dump](#check-a-dump)).
3. Then remove it from the server:

   ```
   sudo rm secrets/backup_identity
   ```

   The backups go on: they need only the public key. *Why remove it: someone who takes the server or its disk should
   not also get the key to every older dump.*

The recovery kit of the first-run wizard (coming with field encryption, 0.2.0) will hand out this key together with
the key for the encrypted fields, and ask you to remove the file afterwards.

**A lost private key cannot be replaced: without it the dumps are worthless.** If it is lost while the server still
runs, make a new key pair and a fresh dump at once:

```
sudo rm -f secrets/backup_recipient secrets/backup_identity
docker compose up -d --force-recreate init backup
docker compose exec backup kalibri-backup now
```

Then keep the new private key as above.

The older dumps stay locked; delete them when the new dumps are copied elsewhere.

### Your own keys instead

If you already use age, give your own public keys instead of the generated pair: in `.env`

```
KALIBRI_BACKUP_RECIPIENTS=age1...,age1...
```

then `docker compose up -d`. Several keys are separated by commas; any one of them opens a dump (for example yours and
a second one in a safe). Post-quantum keys (`age1pq1...`) and classic ones (`age1...`) cannot be mixed. A new key pair
can be made with the backup image, without installing anything:

```
docker compose run --rm -T --no-deps --entrypoint age-keygen backup > kalibri-backup-key.txt
```

The public key is in the file's second line (`# public key: ...`). With `KALIBRI_BACKUP_RECIPIENTS` set, `init`
makes no key pair; one it made before stays in `secrets/` until you delete it. Dumps made before the change still
need the old key.

## Copy the backups elsewhere

A backup on the same disk does not survive the disk. Copy `backup/` regularly to another machine or a USB disk, for
example:

```
sudo rsync -a backup/ /mnt/usb/kalibri-backup/
```

The dumps are encrypted, so the other place need not be trusted. Keep, separately from them:

- the private key (above),
- `secrets/secret_key`: it protects the second factors (authenticator secrets and recovery codes). A restore with
  another `secret_key` keeps all data, but nobody's second factor works; then
  `docker compose exec app kalibri admin reset-totp <user>` removes it per user,
- your `.env`, if you have one.

## Check a dump

Whether your saved key opens a dump, without changing anything:

```
docker compose run --rm -T --no-deps backup check daily/kalibri-YYYY-MM-DD.dump.age < kalibri-backup-key.txt
```

It answers `backup: readable: ... (N entries)`, or that the key does not open it. The key is read from standard input
and kept in memory only.

## Restore a dump

A restore replaces everything in the database by the dump. Use the version of Kalibri the dump comes from, or a newer
one, which updates the restored database when it starts.

In the folder with `compose.yaml`, the file name relative to `backup/`:

```
docker compose stop app
docker compose run --rm -T backup restore --replace daily/kalibri-YYYY-MM-DD.dump.age < kalibri-backup-key.txt
docker compose up -d
```

The restore first checks that the key opens the dump and that the app is stopped, and changes nothing if not. With
`--replace` it then keeps the current state, encrypted, in `backup/before-restore/`, empties the database and fills it
from the dump, all or nothing. Without `--replace` it restores only into an empty database. When the private key is
still on the server, give it with `sudo cat secrets/backup_identity | docker compose run ...` instead of `< file`.

Sign in afterwards and look around; delete the file in `before-restore/` once you are sure.

### On a new machine

1. Follow [Installation](Installation.md) up to `docker compose up -d`, but do not run it yet.
2. Next to `compose.yaml`, put your `.env` (if you had one), the folder `secrets/` from the old machine (at least
   `secret_key` and `backup_recipient`) and the folder `backup/` with the dumps. Copy them with `sudo rsync -a` (or
   `sudo cp -a`), which keeps their owners: the backup container (user 70) must be able to read the dumps.
3. Start only the database, restore into it, then start everything:

   ```
   docker compose up -d db
   docker compose run --rm -T backup restore daily/kalibri-YYYY-MM-DD.dump.age < kalibri-backup-key.txt
   docker compose up -d
   ```

Without the old `backup_recipient`, `init` makes a new key pair, and the new dumps need the new private key: keep it
as above.

*Why only into an empty database: an older dump does not know the tables of a newer version; left standing, they would
stop the app from updating the restored database.*

## The export in the app is not a backup

"Export" in the app (coming with 0.2.0) gives one user a copy of what they can see. It holds no accounts, no settings
and nothing of other people.
