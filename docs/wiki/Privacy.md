# Privacy

What Kalibri stores, who can read it, and what leaves the server. A list of weapons with serial numbers and the name
of the owner is worth protecting, so the app stores no more than it needs.

## What leaves the server

Nothing. The app calls no other server: no telemetry, no error reports, no update check, no fonts or scripts from
elsewhere, and a link you enter (to a shop, say) is only opened when you tap it. The one exception is
[single sign-on](Installation.md#single-sign-on): if you configure it, the app talks to that provider.

Outside the app itself, Docker downloads the images from their registries when you install or update, and the backups
stay in `backup/` until **you** copy them somewhere.

## What is not stored at all

No storage places, no photos, no documents or scans, no permit records. Do not type such things into a notes field.

## Three kinds of data

| Class | What | How it is protected |
|---|---|---|
| A, secret | Serial numbers, private notes on items, the lender of a borrowed weapon, buyer and remark of a sale or other disposal, the secrets of the second factor | Encrypted by the app before it reaches the database. Never in lists, logs, caches or drafts; shown only when you tap |
| B, private | What you own, stock, prices, shooting sessions, places, events, participants' names, settlements | Only for the signed-in owner. In the database in clear, so that it can be summed and sorted: protected by access control, encrypted backups and **your** disk encryption |
| C, account | Passwords (only as a slow hash), second factor state, sign-ins, the record of sign-ins and sensitive actions | Only as hashes where possible |

So: someone who gets a copy of the database, but not the key files, cannot read your serial numbers, but can read what
you own. Someone who takes the whole server without disk encryption can read everything. Encrypt the disk
([Installation](Installation.md#before-you-start-encrypt-the-disk)).

Whoever runs the server (root) can read everything, including the key files. If someone else hosts Kalibri for you,
you trust that person.

## Other accounts on the same server

Each account has its own inventory. Nobody, an admin included, sees another account's inventory in the app.

## Names of other people

Events hold the first names of participants; items can hold the lender or buyer (encrypted). Keep them as short as
they need to be: a first name is enough for an event.

## On your phone

- **Diskretmodus** (the eye at the top) hides counts, prices and totals, names items by label or model only and hides
  the statistics. It is a setting of that device.
- The app keeps its own files on the phone, never data from the server. A form you have not saved is kept as a draft
  on the device, without serial numbers, private notes or passwords, and removed when you save, discard or sign out.
  The import also remembers there which column you mapped to which field.
- A sign-in ends after 7 days without use and after 30 days at the latest. Start page → Sicherheit lists the devices
  you are signed in on; sign out a lost phone there, or all others at once.

## Files you make

The [export](Events.md#export) and the [import](Import.md) ask you to confirm your sign-in first. An exported file is
**not encrypted**: it holds your inventory, and with "Mit Seriennummern, …" also the secret fields. Keep it like the
recovery kit, or delete it. An uploaded import file is kept in memory only, for at most 30 minutes.

## Records

The app keeps a record of sign-ins, failed sign-ins and sensitive actions (exports, imports, the recovery kit, account
changes) in its database, without field values, passwords or keys. The client address in it is kept in full for 30
days, then only its network; an entry is deleted after 400 days. You see your own entries on start page → Sicherheit,
"Protokoll": a sign-in you do not know is a reason to change your password and sign out the other devices. An admin
also sees the sign-ins and account changes of every account there, but never what others do with their inventory. The container logs (`docker compose logs`) stay on your server and can hold the client
address of a failed sign-in.

## Deleting

Deleted items, boxes, sessions and events can be restored from the trash for 30 days. "Endgültig löschen" and
"Papierkorb leeren" remove them at once. Backups made before still hold them: daily dumps for 30 days, monthly ones for
12 months, and the files in `backup/before-restore/` until you delete them ([Backups](Backups.md)). To remove
everything, see [Installation](Installation.md#remove-it) and delete your copies of the backups.
