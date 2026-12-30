# Open questions

Every open question has a default, so building goes on without waiting. "Needed by" names the build step that the
answer could change ([build-plan.md](build-plan.md)). Answers go into the decision log in
[README.md](README.md) and into the file they affect.

State: 2026-12-27. The friend answered the first round (F-1 to F-37); the answers are in the decision log and
summarised at the end of this file.

## Open: for the friend

Asked in German; the English is for the repository. A follow-up was sent on 2026-12-27.

| # | Question | Default until answered | Needed by |
|---|---|---|---|
| F-38 | Lot number (was F-6; he asked what it is: the maker's batch number printed on the box, useful when a batch misfires or is recalled). Record it? | An optional field on the box | M1.8 |
| F-39 | Starting round count (was F-22): how many shots did each weapon have before the list? | A starting value per weapon, plus the mark "Vorgeschichte unbekannt" for second-hand weapons; the count then reads "N Schuss seit Erfassung (Vorgeschichte unbekannt)" | M1.5, M2.5 |
| F-40 | The old usage log (was F-23): was every row of it also deducted in "Verschleiss" of the boxes? | Assumed yes, or at least that Verschleiss is the truth: the log is imported as history only (it counts for the weapons, it does not change the stock) | M2.7 |
| F-41 | Preparation and cleaning: one amount for every weapon, or an amount per weapon? | A default amount per weapon (on the item), editable per event | M1.5, M3.2 |
| F-42 | Range rent: split by shots or equally? His sample sheet split it equally among three; his answer F-25 says by shots for every line | The split is chosen per cost line; the default is by shots (built so in M3.1) | M3.1 |
| F-43 | His server: which hardware and system, is Docker installed, is it reachable from outside (VPN) or only at home, is the disk encrypted? | Any machine with Docker (amd64 or arm64); home network only; the install guide asks for disk encryption | M0.14, M0.19, M1.14 |
| F-44 | Phone: iPhone or Android, which browser? | Both are tested; the first real trial is on his model | M0.17 |
| F-45 | Wish list (was F-37): what did he always want from the Excel list and never get? | Nothing assumed | M1 |
| F-46 | New numbers after the import. His old boxes are numbered per brand and calibre, new ones per product. A new box of load A can then get a number that an old box of load B (same brand and calibre) already carries. Is that fine (the box also says which load it is), or should each product continue after the highest number of its old brand-and-calibre group? | As he decided: each product continues after its own highest number | M1.12 |
| F-47 | "Mich einbeziehen": does the switch apply to the preparation only, or to every cost that is split by shots (rent too)? | Preparation only; he always carries his part of the rent and his own ammunition (built so in M3.1) | M3.1 |
| F-48 | Which weapons count for the preparation amount: only his own, or also borrowed weapons and a participant's own gun? | Every weapon of his inventory used at the event, own or borrowed (a borrowed one with amount 0 unless he sets one); a foreign weapon typed as text never counts | M3.2 |
| F-49 | Preparation split: the total over all weapons by each participant's total shots (as answered), or each weapon's amount by the shots with that weapon? | The total by total shots (built so in M3.1) | M3.1 |

## Open: for the owner

| # | Question | Default | Needed by |
|---|---|---|---|
| O-3 | Stack: take Gefuel's foundation as proposed? The app got smaller with the answers (one user, no offline, no files) | Yes ([architecture.md](architecture.md) 1) | M0.2 |
| O-4 | Copy from Gefuel's current `main` or from an older, smaller state? | Current `main`, cut down part by part | M0.2 |
| O-5 | Licence AGPL-3.0-or-later with name and logo excluded, as Gefuel? | Yes | M0.1 |
| O-7 | Sessions end after 7 days without use and 30 days at most: acceptable for the friend? | Keep | M0.8 |
| O-8 | Encrypted backups with `age` and a generated key pair, private key in the recovery kit: acceptable extra step in the wizard for a user who installs it himself? | Yes; the wizard explains it in three sentences. Built in M0.15 without the wizard part: the kit is one file for both keys (M1.1), the three sentences are in [flows.md](flows.md) | M0.15, M1.1 |
| O-14 | GitHub: issues open to the public from the start? | Yes, with a template that forbids real data; private vulnerability reporting on | M0.19 |
| O-16 | Who installs and updates on the friend's server: he alone with the wiki, or the owner with him the first time? The owner should not keep access to that server | He installs with the wiki page, the owner at hand; no remote access for the owner | M0.19 |
| O-17 | How does the owner support the first real import without seeing the file? | The friend runs the preview on his instance and reads out or screenshots warnings without serial numbers; the fixtures are extended from what is found | M1.14 |
| O-19 | Vault mode and passkeys left the plan (decision log). Agreed? | Yes; disk encryption on his server covers the case for all data | |
| O-20 | Cost of a session's rounds: by their place in the box's ledger, computed when read (the parts of a box add up to its price; deleting or editing an earlier session moves a later one's cost by up to one Rappen per box), or fixed when booked (never moves, but the parts of a box no longer add up after a deletion)? | By place, computed when read (built in M2.2, [data-model.md](data-model.md) 7.1) | M2.8 |

## Legal context to confirm (not advice)

Not questions the app answers. Listed so that nobody assumes the app covers them.

| # | Topic | Position of the app |
|---|---|---|
| L-1 | Which records Swiss law expects a private owner to keep (contracts, permits) and for how long | The app keeps no documents and no permit records (decided). The buyer of a sold item can be noted; that note does not replace any paper the law asks for |
| L-2 | Storage rules for weapons and ammunition | The app has no storage-place field and gives no guidance |
| L-3 | Letting others shoot one's weapons and ammunition at an event, and taking money for it (ammunition at purchase price, an amount per weapon for preparation and cleaning) | The settlement splits costs among friends; whether and how that is allowed in a given setting, and whether an amount per weapon is still "sharing costs", is for the friend to check |
| L-4 | Borrowed weapons (army, club, friend) in a private list | The app records what the user types; it does not know or check the terms of a loan |
| L-5 | Names of participants, buyers and lenders | Personal data of third persons, kept minimal: a first name per event; buyer and lender optional and encrypted |

## Answered

Short form; the wording and the reasons are in the decision log.

| # | Topic | Answer |
|---|---|---|
| F-1 | Inventory number | Per exact product; imported numbers kept (see F-46) |
| F-2 | Bolts and arrows | Numbered |
| F-3 | Newer box before an older one | A hint, never a block |
| F-4 | Labels | By hand; labels out of the plan |
| F-5 | Low stock | Threshold per calibre, set by the user |
| F-6 | Lot number | Follow-up F-38 |
| F-7 | Currency | CHF only |
| F-8 | Reloading | No |
| F-9 | Art and Unterklasse | Freely extensible; "Zubehör" is its own Art |
| F-10 | Accessories | No separate sheet; inventory entries assigned to a weapon, movable; in M1 |
| F-11 | Prices | Catalogue and paid; no current value |
| F-12 | Storage place | No such field |
| F-13, F-16 | Documents, permits, firearms pass | None; attachments out of the plan |
| F-14 | Disposal | Date, price, buyer, remark |
| F-15 | Borrowed weapons | Inventory entries marked "Leihwaffe"; foreign text stays for one-off cases |
| F-17 | Where sessions are typed | Phone and PC; no offline capture; draft on the device; fast desktop entry |
| F-18, F-19, F-20 | Session details | Date and remark only |
| F-21 | Maintenance reminders | No |
| F-22 | Starting round count | Follow-up F-39 |
| F-23 | Old usage log | Follow-up F-40 |
| F-24 | Price for the others | Purchase price of the box; a price per event can be typed |
| F-25 | Splits | By shots as the default; equal available |
| F-26 | Preparation and cleaning | Amount per weapon used, split by shots, switch "mich einbeziehen" (see F-41, F-47 to F-49) |
| F-27 | Rounding | None |
| F-28 | Output | Text to copy per participant; "bezahlt" tick |
| F-29 | Participants | Names per event; no access, no list to manage |
| F-30 | Old settlements | Stay in Excel |
| F-31 | Other costs | Range rent mainly; the rest under "Sonstiges" |
| F-32 | Access for others | Nobody |
| F-33 | Where it runs | On his own server (resolves O-1; see F-43) |
| F-34 | Devices | Phone at the range, PC for inventory and settlement (see F-44) |
| F-35 | Size of the real file | A few hundred boxes and usage rows, a few dozen items, same structure |
| F-36 | German terms | Confirmed |
| F-37 | Wish list | Not answered; follow-up F-45 |
| O-1 | Who hosts | The friend (F-33) |
| O-2 | Reach from the range | Not needed (F-17); the rest in F-43 |
| O-9 | Backup target | Part of F-43 and the go-live checklist |
| O-10 | Final name | Kalibri, used in the code from M0.1 |
| O-12 | Hosting for others | Not blocked, nothing built for it (F-32) |
| O-13 | Attachments in the database or as files | Moot: no attachments |
| O-15 | Show mockups and glossary to the friend | Done in substance: terms confirmed (F-36) |
| O-6 | Second factor required by default | Yes, as an instance setting; `REQUIRE_SECOND_FACTOR=off` for a home-only instance. Built in M0.11 |
| O-11 | Name and icon on the phone | Neutral: "Kalibri" and the hummingbird, no description (M0.17) |
| O-18 | Pull to refresh if Gefuel's is not finished | It was: taken from Gefuel 0.13.2 in M0.17 |
