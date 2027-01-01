# Backups

Kalibri saves an encrypted copy of its database every night in the folder `backup/` next to `compose.yaml`. Only a
private key opens these copies: Kalibri makes it at the first start, and you keep it away from the server, in a
password manager or on paper. Copy the folder `backup/` to another machine now and then; nobody can read it there
without the key, and without the key you cannot restore it either.

The first-run wizard hands you both keys you need away from the server in one file, the **recovery kit**: the private
key of the backups and the recovery key of the encrypted fields (serial numbers, private notes). See
[The recovery kit](#the-recovery-kit).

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

The recovery kit of the first-run wizard carries it (see [The recovery kit](#the-recovery-kit)); the wizard then asks
you to remove the file from the server. Without the wizard, or for an instance set up before 0.2.0:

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

## The recovery kit

Serial numbers, private notes on items and the names of lenders and buyers are encrypted inside the database with a
**data key** (the other data is protected by the backup encryption and the server's disk encryption). The data key is
stored only wrapped:

| What opens the data key | Where it is |
|---|---|
| The key file `secrets/data_key` (or `DATA_KEY` in `.env`), made at the first start | On the server; owner the app (65532), mode `600`. The backup container cannot read it |
| The recovery key of the recovery kit | Only in the kit, away from the server. Kalibri keeps no copy |

The first-run wizard makes the kit: one text file to download (or a page to print) with the recovery key, the backup
private key while `secrets/backup_identity` is still on the server, and what each is for. The wizard does not finish
until you confirm that the kit is stored away from the server. Then remove the backup private key from the server:

```
sudo rm secrets/backup_identity
```

The kit file is a valid age key file: the backup restore takes it as it is (`< recovery-kit-kalibri-YYYY-MM-DD.txt`),
and so does `recover-data-key` below.

A new kit can be made at any time under start page → Sicherheit (admins, after confirming the sign-in). It replaces
the old one: the old recovery key opens nothing afterwards, so store the new kit and destroy the old one. A new kit no
longer contains the backup private key once you removed it from the server: keep the kit that has it.

**If the server and the kit are both lost, the encrypted fields are lost.** Everything else comes back from a backup.

On the server (in the folder with `compose.yaml`):

```
docker compose exec app /app/kalibri admin key-status                                  # does the key file open the data key? is there a kit?
docker compose exec -T app /app/kalibri admin recover-data-key < recovery-kit-kalibri-YYYY-MM-DD.txt
docker compose exec app /app/kalibri admin rotate-key-file                             # a new secrets/data_key
```

- `recover-data-key` opens the data key with the recovery key and wraps it for the current key file, after a restore
  without `secrets/data_key` or with a new `DATA_KEY`. The app needs no restart. When the key file opens it already, it
  only checks the recovery key (try it once after storing the kit). Instead of the file, the recovery key can be typed
  as one line.
- `rotate-key-file` writes a new `secrets/data_key` and wraps the data key for it; the stored values stay as they are
  and the kit stays valid. Replace the copy of `secrets/data_key` with your backups. With `DATA_KEY` in `.env`, put a
  new value there (`openssl rand -base64 32`), `docker compose up -d`, then use `recover-data-key`.
- `replace-lost-data-key --confirm`, only when neither the key file nor the recovery key opens the data key any more:
  makes a new data key. The encrypted fields stored so far stay unreadable (they can be typed again), the old kit is
  void: make a new one.

A new data key, every encrypted field encrypted again with it (for example after the data key may have been seen):
the app must be stopped, the command refuses while anything else is connected to the database.

```
docker compose stop app
docker compose run --rm --no-deps app admin rotate-data-key
docker compose up -d
```

- `rotate-data-key` keeps the key file, makes a new data key, encrypts every stored value again and wraps the new
  key for the key file, all at once: if it fails, nothing has changed. Values that could not be read before stay
  unreadable. The recovery kit opened only the old data key and is removed: make a new one and destroy the old one.
  Backups made before still need the old kit or the old key file.

## Copy the backups elsewhere

A backup on the same disk does not survive the disk. Copy `backup/` regularly to another machine or a USB disk, for
example:

```
sudo rsync -a backup/ /mnt/usb/kalibri-backup/
```

The dumps are encrypted, so the other place need not be trusted. Keep, separately from them:

- the recovery kit (above), or at least the private key,
- `secrets/secret_key`: it protects the second factors (authenticator secrets and recovery codes). A restore with
  another `secret_key` keeps all data, but nobody's second factor works; then
  `docker compose exec app /app/kalibri admin reset-totp <user>` removes it per user,
- `secrets/data_key`: it opens the encrypted fields. Without it the recovery key of the kit does the same
  (`recover-data-key`),
- your `.env`, if you have one.

What a restore needs:

| You have | You get |
|---|---|
| A dump, the backup private key, and `secrets/data_key` or the recovery kit | Everything |
| A dump and the backup private key, but neither `secrets/data_key` nor the recovery key | Everything except the encrypted fields: they show as not readable and can be typed again (after `replace-lost-data-key --confirm`) |
| A dump without the backup private key | Nothing |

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

### What `before-restore/` holds

Each restore with `--replace` that found data writes one file, `backup/before-restore/kalibri-YYYY-MM-DDTHHMMSSZ.dump.age`
(the time in UTC): the whole database as it was a moment before, encrypted to the same key as the nightly dumps. It is
the way back from a restore of the wrong dump:

```
docker compose stop app
docker compose run --rm -T backup restore --replace before-restore/kalibri-YYYY-MM-DDTHHMMSSZ.dump.age < kalibri-backup-key.txt
docker compose up -d
```

These files are not part of the 30 daily and 12 monthly dumps and are never deleted by the backup: remove them by hand
(`sudo rm backup/before-restore/...`) once the restored state is right. A restore that fails leaves the database
empty and says which file in `before-restore/` holds the state from before.

### On a new machine

1. Follow [Installation](Installation.md) up to `docker compose up -d`, but do not run it yet. Encrypt the disk of
   this machine too.
2. Next to `compose.yaml`, put your `.env` (if you had one), the folder `secrets/` from the old machine (at least
   `secret_key`, `data_key` and `backup_recipient`) and the folder `backup/` with the dumps. Copy them with `sudo rsync -a` (or
   `sudo cp -a`), which keeps their owners: the backup container (user 70) must be able to read the dumps. Where the
   owners got lost on the way (a USB stick, a cloud folder), set them again: `sudo chown 70:70` on the dumps, and
   `sudo chown 65532:65532` and `sudo chmod 600` on `secrets/secret_key` and `secrets/data_key`.
3. Start only the database, restore into it, then start everything:

   ```
   docker compose up -d db
   docker compose run --rm -T backup restore daily/kalibri-YYYY-MM-DD.dump.age < kalibri-backup-key.txt
   docker compose up -d
   ```

Without the old `backup_recipient`, `init` makes a new key pair, and the new dumps need the new private key: make a
new recovery kit (start page → Sicherheit) and keep it. Without the old `data_key`, the app makes a new key file and the
encrypted fields stay closed until `recover-data-key` with the recovery kit (see [The recovery kit](#the-recovery-kit)).

*Why only into an empty database: an older dump does not know the tables of a newer version; left standing, they would
stop the app from updating the restored database.*

## Try a restore once

A backup is only known to work once it was restored. Do it once before real data goes in, and again after you change
how the backups are kept: on another machine with Docker (a laptop will do), with nothing but what you would have
after losing the server.

1. On the other machine, in an empty folder, put the `compose.yaml` of your release, your `.env` without `PUBLIC_URL`
   and `KALIBRI_BIND` (if you have one), and **one** dump copied from your copies of `backup/` (not from the server)
   into `backup/daily/`. Also copy `secrets/secret_key` from where you keep it into `secrets/`, so that the second
   factor works. The containers run as their own users, so give both files to them, or they cannot be read:

   ```
   mkdir -p backup/daily secrets
   cp /path/to/your/copies/kalibri-YYYY-MM-DD.dump.age backup/daily/
   sudo cp /path/to/your/copies/secret_key secrets/secret_key
   sudo chown 70:70 backup/daily/kalibri-YYYY-MM-DD.dump.age
   sudo chown 65532:65532 secrets/secret_key && sudo chmod 600 secrets/secret_key
   ```
2. Start only the database and restore with the **recovery kit** as the key:

   ```
   docker compose up -d db
   docker compose run --rm -T backup restore daily/kalibri-YYYY-MM-DD.dump.age < recovery-kit-kalibri-YYYY-MM-DD.txt
   docker compose up -d
   ```

3. The new install has a new key file of its own, which does not open the data key of the dump. Open it with the kit,
   as after losing `secrets/data_key`:

   ```
   docker compose exec -T app /app/kalibri admin recover-data-key < recovery-kit-kalibri-YYYY-MM-DD.txt
   ```

4. Open <http://localhost:8080>, sign in with your usual name, password and code, and reveal a serial number: when it
   shows, both keys of the kit work.
5. Remove the trial: `docker compose down`, then delete the folder (`sudo rm -rf` it: it holds a copy of the
   inventory).

Both instances use the same network ranges; run the trial on another machine, or stop the real one meanwhile.
`./dev restore-check` of the repository does the same with invented data on every release. To check that a new
version updates one of your dumps, without a second install, see [Updates](Updates.md#check-an-update-on-your-own-data).

## The export in the app is not a backup

"Export" in the app gives one user a copy of what they can see (start page → Export). It holds no accounts, no
settings and nothing of other people.
