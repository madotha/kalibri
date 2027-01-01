# First steps

What to do after [Installation](Installation.md), before the inventory holds anything real. It takes about a quarter
of an hour. When you are done, go through the [Go-live checklist](Go-live-checklist.md).

## Sign in for the first time

1. Read the first password from the log, in the folder with `compose.yaml`:

   ```
   docker compose logs app | grep "KALIBRI FIRST RUN"
   ```

2. Open the address of the app and sign in as `admin` with that password. Kalibri asks for a new password right away
   (at least 12 characters; a passphrase of four or five words is easiest). You may also pick another username here.
3. Set up the second factor: scan the code with an authenticator app (any app for one-time codes will do) and type
   the code it shows. Keep the recovery codes shown afterwards in your password manager: each signs you in once
   instead of a code, for example when the phone is lost.

The first password works only once and is not shown again; if it is lost, see
[Installation](Installation.md#forgotten-name-or-password).

## The recovery kit

The wizard then makes the **recovery kit**: one text file with

- the **recovery key** of the encrypted fields (serial numbers, private notes, lenders and buyers), and
- the **private key of the backups**, while it is still on the server (`secrets/backup_identity`).

Download it (or print the page) and store it **away from the server**: in your password manager, or on paper in a
safe place. The wizard does not go on until you confirm that. Without the kit, a lost server means lost backups and
unreadable serial numbers; see [Backups](Backups.md#the-recovery-kit) for what each key does.

## Delete the backup key from the server

Once the kit is stored, the private key of the backups no longer needs to be on the server. Check first that the
stored kit opens a backup (the first one was written at the first start):

```
sudo ls backup/daily/
docker compose run --rm -T --no-deps backup check daily/kalibri-YYYY-MM-DD.dump.age < recovery-kit-kalibri-YYYY-MM-DD.txt
```

It answers `backup: readable: ...`. Then delete the key from the server:

```
sudo rm secrets/backup_identity
```

The backups go on: they need only the public key. Until the file is gone, the overview of an admin shows this as an
open task. *Why: someone who takes the server or its disk should not also get the key to every older backup.*

Check the recovery key too, once: on the server it is read and checked without changing anything
(the key file opens the data key already):

```
docker compose exec -T app /app/kalibri admin recover-data-key < recovery-kit-kalibri-YYYY-MM-DD.txt
```

It answers "The recovery code is right." Delete the kit file from the server afterwards if you copied it there.

## Name, language and the second account

The last step of the wizard asks for the name of the instance (shown on the sign-in page and in the recovery kit) and
the language for new accounts. Each person changes their own language later in the app.

Kalibri keeps one inventory per account. To let someone else use the instance with an inventory of their own, an
admin creates an invitation link (start page → Verwaltung →
Einladungen) and sends it by messenger; it works once, for seven days.

## Try it with demo data

<img src="images/overview.png" width="320" alt="The start page with open tasks and the last sessions (demo data)">

To look around before entering anything real, an admin on the server can fill an **empty** inventory with invented
data (weapons with accessories, a borrowed and a sold one, ammunition with numbered boxes and movements, a few
shooting sessions; every serial number starts with `DEMO-`):

```
docker compose exec app /app/kalibri admin demo-seed <username>
```

It refuses an inventory that holds anything already, also in the trash. The demo sessions are from 2025 and 2026: pick
such a year under "Zeitraum" on the statistics page. Use a second account for the demo (an
invitation), so that your own inventory starts empty.

## Then

- Record what you own in [Inventory](Inventory.md) and [Ammunition](Ammunition.md), or bring the old spreadsheets in
  with the [Import](Import.md).
- Put Kalibri on the phone: [Phone](Phone.md).
- Log the first visit to the range: [Shooting sessions](Sessions.md).
- Before real data goes in: [Go-live checklist](Go-live-checklist.md).
