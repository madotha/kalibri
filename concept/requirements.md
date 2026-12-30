# Requirements

Sources: the friend's list (three numbered blocks), the owner's summary ("calculations for events/trainings"), the
two Excel files (four sheets), the friend's answers of 2026-12-27 and the rules of the owner's other projects.
Every requirement has an ID; the build plan names the step that delivers it ([build-plan.md](build-plan.md),
"Coverage").

Scope: **MVP** = up to release 0.4.0 (M1 to M3); **Later** = M4 or after 1.0, where marked only on request;
**Never** = decided against.

## 1. Stated by the friend

| ID | Requirement (source) | Covered by | Scope |
|---|---|---|---|
| R-01 | Record all weapons, knives, swords and similar items (1) | One `item` table for every kind; categories are a list the user extends ([data-model.md](data-model.md) 3) | MVP |
| R-02 | Per item: category, model, description/remark, serial number, vendor, link to the vendor, "etc." (1.1) | Item fields, plus manufacturer, calibre, purchase date, article number, condition, own label | MVP |
| R-03 | Price, possibly list price and price effectively paid (1.1) | `list_price` and `paid_price`, both optional; no current value | MVP |
| R-04 | An overview of the inventory (1.2) | Inventory list with search, filter, grouping by Art/Unterklasse, count and value totals; overview page | MVP |
| R-05 | Accessories built into a weapon (1.3) | Accessories are normal inventory entries, assigned to a weapon and movable to another; from/to dates are stored from the start | MVP (history view Later) |
| R-06 | Record all ammunition, every purchased box inventoried (2, 2.2) | `ammo_box`, one row per box | MVP |
| R-07 | Per box: Art, calibre, manufacturer, description, inventory number, rounds in the box, rounds shot, price per box, price per round, purchase date, vendor, article number, link, "etc." (2.1) | `ammo_type` (Art, calibre, brand, description) + `ammo_box` (the rest), plus lot number and remark | MVP |
| R-08 | Inventory number ascending per exact product (2.1; answer F-1) | One number sequence per ammunition type, assigned automatically, editable, never reused; bolts and arrows too | MVP |
| R-09 | Keep the current stock in view (2.2) | Stock view by calibre, then product, then box; totals in rounds and CHF; low-stock threshold per calibre | MVP |
| R-10 | Know which ammunition is the oldest (2.2) | Boxes ordered by purchase date and number; "oldest first" is the default when booking; a hint when a newer box is chosen | MVP |
| R-11 | Record the number and brand of shots with a weapon (3.1) | `range_session` with `session_line` (weapon, ammunition, shots) | MVP |
| R-12 | See when which weapon was used how intensively (3.2) | Round count per weapon, timeline and totals per year and month | MVP |
| R-13 | Book the consumption out of the ammunition inventory directly (3.3) | Saving a session creates the movements; no second entry | MVP |
| R-14 | A field for foreign ammunition that is not inventoried (3.4) | Line with free-text ammunition (brand, description, calibre); counts for the weapon, books no stock | MVP |

## 2. Stated by the owner

| ID | Requirement | Covered by | Scope |
|---|---|---|---|
| R-15 | Calculations for events and trainings: who shot what, who owes how much | `event` with `settlement` ([data-model.md](data-model.md) 6) | MVP |

## 3. Implied by the sheet "Weapons & Tools"

| ID | Observation in the sheet | Requirement | Scope |
|---|---|---|---|
| R-16 | Two columns Art (Messer, Schusswaffe, Werkzeug) and Unterklasse (Fixed Blade, Taschenmesser, Pistole, Armbrust, Armbrustpistole, Schalldämpfer, Multitool) | Two-level classification; both levels are lists the user extends and renames freely; "Zubehör" is an Art of its own | MVP |
| R-17 | Own columns for Hersteller, Modell, Kaliber, Kaufdatum | Manufacturer, model, calibre and purchase date are fields, not free text | MVP |
| R-18 | Rows without serial number, without calibre, without link; the same placeholder serial on several rows | Only Art and model are required; a serial number need not be unique (hint, no error) | MVP |
| R-19 | A suppressor is a row of its own, under Schusswaffe, with calibre and thread in the description | Parts that matter on their own are items with their own serial number and calibre; the import proposes the Art "Zubehör" for them | MVP |
| R-20 | Accessories hidden in the description ("3x Magazin", "mit … Scope", "mit Lederetui") | Items have a quantity; accessories can be separate items; the description stays for the rest | MVP |

## 4. Implied by the sheet "Amunation"

| ID | Observation in the sheet | Requirement | Scope |
|---|---|---|---|
| R-21 | Art includes Armbrustbolzen; "Grösse" is "20 Zoll"; 2 of 3 bolts "used" | Ammunition classes are a list; a calibre can be any size text; reusable ammunition (bolts, arrows) is booked out only when lost or broken | MVP |
| R-22 | "9mm Para/Luger" in one sheet, "9mm Luger" in another, "9mm Para" on the weapon | One calibre with aliases; every spelling finds it | MVP |
| R-23 | "Noch verfügbar" is the formula Stück minus Verschleiss | Remaining is derived, never typed, and can never be below 0 or above the box size | MVP |
| R-24 | Price "-" on one row; price per piece is Preis Total / Stück; the settlement sheet has a price per piece without a total | The price is optional; either the box price or the price per round is typed, the other is calculated | MVP |
| R-25 | Two or three identical rows that differ only in InvNr; box sizes 2, 3, 4, 5, 10, 25, 50 | A purchase of N identical boxes is one entry; any box size | MVP |
| R-26 | Columns Art. Nr., Link, Bemerkung; a Kaufort that is a shooting club | Article number, link and remark per box (defaults from the product); a vendor can be a shop, a club or a person | MVP |

## 5. Implied by the sheet "Waffen Verbrauch"

| ID | Observation in the sheet | Requirement | Scope |
|---|---|---|---|
| R-27 | Columns Datum, weapon (Hersteller, Modell, Seriennummer), ammunition (Grösse, Marke, Beschreibung), Verbrauch, Ort, Anlage, Bemerkung; several rows with the same date and place | A session has a date, a place, a facility and a remark, and several lines; a line has its own remark. No time, no kind of shooting, no results | MVP |
| R-28 | The ammunition is named by product, not by InvNr | The user picks the product; the app picks the boxes (oldest first) and shows them; the user can override | MVP |
| R-29 | Remark: the count is not exact, because someone else used about 6 of the shells in his own gun | A line can be marked "approximately"; ammunition from the stock can be shot in a foreign weapon (books stock, does not count for an own weapon) | MVP |
| R-30 | Three weapons in the log that are not in the inventory sheet | A line can name a foreign weapon as free text; the import offers to create missing weapons (own or borrowed), to map them or to keep them as text | MVP |
| R-31 | A shotgun with chamber 12/76 shoots 12/70 and 12/67.5 | A weapon can have several calibres, and a calibre can accept others; the picker sorts by it and never blocks | MVP |

## 6. Implied by the sheet "Abrechnung", with the answers F-24 to F-31

| ID | Observation or answer | Requirement | Scope |
|---|---|---|---|
| R-32 | Per box: shots of Person 1 to 4, each times the price per round | Ammunition section: per box and participant a shot count; cost = shots × purchase price per round of that box; a price can be typed for one event | MVP |
| R-33 | Range: 1.5 h × 120, split 1/3 each for three persons, the fourth pays nothing | Cost lines with quantity × rate; an equal split among chosen participants is available | MVP |
| R-34 | A cost split in proportion to each person's shots (F-25: the default for every line) | Split by shots is the default of every cost line | MVP |
| R-35 | Sections Munition, Dienstleistungen, Sonstiges, each with a Zwischentotal, and a Total | Sections with subtotals per participant and a total | MVP |
| R-36 | Column Checksumme on every row: sum of the persons minus the total | The shares of every line add up to the line exactly, in whole Rappen (largest remainder, no rounding to 5 Rappen); the checksum is shown and is 0 by construction | MVP |
| R-37 | Columns Person 1 to Person 4 (F-29: no regular participants) | Participants are names typed per event, completed from earlier events; any number; the user is one of them; no list to manage | MVP |
| R-38 | The sheet repeats Stück, Verschleiss, Noch verfügbar of each box | The shots of an event are session lines: they book the stock and count for the weapons, once | MVP |

## 7. Data ownership

| ID | Requirement | Covered by | Scope |
|---|---|---|---|
| R-39 | Import of the existing Excel file (a few dozen items, a few hundred boxes and usage rows), including its inconsistencies and its old numbering | Import wizard with column mapping, preview, undo ([flows.md](flows.md) 6) | MVP |
| R-40 | Export of everything: CSV and XLSX per area, one complete JSON file | Export page ([flows.md](flows.md) 7). A settlement is exported as text to copy; its XLSX and print view are Later | MVP |
| R-41 | Selling or handing over a weapon archives it with date, price, buyer and remark; its history stays | Item status with a disposal record; deleted rows go to the trash for 30 days | MVP |

## 8. Rules from the owner's other projects

| ID | Requirement | Covered by | Scope |
|---|---|---|---|
| R-42 | German first, English second, from the first screen; CHF, Swiss number and date formats | [architecture.md](architecture.md) 6 | MVP |
| R-43 | Phone-first entry: a session at the range is quick; 44 px targets, 16 px inputs | [flows.md](flows.md) 1 and 3 | MVP |
| R-44 | Signed-in users only; password with second factor; OIDC optional; a local admin as break-glass | [security-and-privacy.md](security-and-privacy.md) 4 | MVP |
| R-45 | Sensitive data protected: encrypted fields, encrypted backups, audit log, masked values on screen | [security-and-privacy.md](security-and-privacy.md) 3, 5, 6 | MVP |
| R-46 | No telemetry and no request to a third party | [security-and-privacy.md](security-and-privacy.md) 7 | MVP |
| R-47 | Public repository without personal data; fake demo and test data only | [repo-and-process.md](repo-and-process.md) | MVP |
| R-48 | Easy install and update on the user's own server: `docker compose up -d` with generated secrets, hardened containers, not reachable from outside by default | [architecture.md](architecture.md) 3 | MVP |
| R-49 | Users see only their own inventory; an instance with several accounts is not blocked, and nothing is shared | [security-and-privacy.md](security-and-privacy.md) 4.2 | MVP |
| R-50 | Accessible and tested: each behaviour tested once at the lowest level; security and data-loss tests never dropped | [repo-and-process.md](repo-and-process.md) 6 | MVP |
| R-51 | Pull to refresh works in the installed PWA (owner, 2026-12-27, for all his projects) | Built in M0.17 with the PWA shell, taken over from Gefuel ([architecture.md](architecture.md) 7) | MVP |

## 9. Added by the friend's answers

| ID | Requirement (answer) | Covered by | Scope |
|---|---|---|---|
| R-52 | Borrowed weapons (army, club, friend) are inventory entries marked "Leihwaffe", lender optional; they appear in the shooting log, book ammunition from his boxes, count rounds, and are left out of value sums (F-15) | `items.ownership = borrowed` ([data-model.md](data-model.md) 3) | MVP |
| R-53 | "Material bereitstellen / Reinigung" is an amount per weapon used at the event; the total is split among the participants by shots; a switch "mich einbeziehen" per event decides whether the user's own shots count (F-26) | Preparation section of the settlement ([data-model.md](data-model.md) 6 and 7.3) | MVP |
| R-54 | The session form keeps unsent input on the device and is fast on the desktop for many lines (F-17) | [flows.md](flows.md) 3 | MVP |
| R-55 | A settlement gives each participant's amount as text to copy (for a chat) and tracks "bezahlt" (F-28) | [flows.md](flows.md) 4 | MVP |
| R-56 | A weapon's round count has a starting value and can be marked "Vorgeschichte unbekannt" (F-22, default until confirmed) | [data-model.md](data-model.md) 3 | MVP |
| R-57 | Defective rounds (for a known or unknown reason) can be entered: in a session line with their count and an optional cause, and out of a box; they leave the stock and cost like fired rounds but are no shots, and a product shows how many of its rounds were defective (owner, 2026-12-30) | [data-model.md](data-model.md) 5.4, [flows.md](flows.md) 3.1, 3.3 and 5.5 | MVP |

## 10. Beyond the request

Ideas with a decision. "Step" points into [build-plan.md](build-plan.md).

| ID | Idea | Scope | Reason | Step |
|---|---|---|---|---|
| B-01 | Oldest-box-first suggestion when booking a session, with override and a hint | MVP | It is the point of numbering the boxes | M2.2 |
| B-02 | Calibre master list with aliases | MVP | Needed for the import and for every sum per calibre | M1.3 |
| B-03 | Compatible calibres per weapon (several calibres; a chamber accepts shorter shells) | MVP | The existing log already needs it (R-31) | M1.3, M2.6 |
| B-04 | Stock ledger: every change of a box is a movement with a reason (session, stock count, given away, defective, lost) | MVP | Makes the stock explainable and corrections honest | M1.8 |
| B-05 | Round count per weapon | MVP | Direct answer to R-12 | M2.5 |
| B-06 | Places and facilities as lists with a default rate for the rent | MVP | Two taps instead of typing; the rate pre-fills the settlement | M2.1 |
| B-07 | Default preparation rate per weapon, editable per event | MVP | Follows from R-53 (default until F-41 is answered) | M1.5, M3.2 |
| B-08 | Finalising a settlement freezes it (prices and shares are stored) | MVP | A later price correction must not change what people already paid | M3.2 |
| B-09 | Discreet mode and masked serial numbers | MVP | Shoulder-surfing at the range | M1.6 |
| B-10 | Low-stock threshold per calibre with a hint on the overview | MVP | Confirmed by the friend (F-5) | M2.6 |
| B-11 | Quick range mode on the phone: repeat the last session's lines, big steppers, last used first | MVP | The success criterion "under 60 seconds" | M2.3 |
| B-12 | Value of a weapon as configured (with the accessories assigned now) | MVP | Falls out of the assignment | M1.7 |
| B-13 | Statistics: cost per session and per shot, price trend per product, reach of the stock at the current pace | Later (M4) | Basic numbers are in M2; the charts can wait | M4.1 |
| B-14 | History view of accessories (what was on which weapon when); round count of an accessory from that time | Later (M4) | The dates are stored from M1; only the view is missing | M4.2 |
| B-15 | Print view and XLSX of a settlement | Later, on request | The friend starts with text to copy (F-28) | |
| B-16 | Attachments (receipt, photo), documents, permit and firearms-pass records | Later, only on request | The friend wants none (F-13, F-16); no upload handling, no such data to protect | |
| B-17 | Maintenance log and reminders by round count | Later, only on request | The friend wants none (F-21) | |
| B-18 | Labels for boxes with number and code | Later, only on request | Numbers are written by hand (F-4) | |
| B-19 | Vault mode: the data key exists only in memory after a passphrase is typed | Later, on request | On the user's own server, disk encryption covers a stolen server for all data; the key design keeps the door open | |
| B-20 | Passkeys as second factor | Later | TOTP is enough for one user | |
| B-21 | Import of old settlement sheets | Never | They stay in Excel (F-30) | |
| B-22 | Scanning the barcode of a box to pick the product | Later | Saves little once the product list exists | |
| B-23 | Read-only API token for a home dashboard | Later | Every token is attack surface; off by default if it comes | |
| B-24 | Offline capture with sync | Never | Without signal the friend types at home (F-17); the draft on the device covers a lost connection | |
| B-25 | Sharing an inventory with another user | Never | One user, nobody else gets access (F-32) | |
| B-26 | Other currencies | Never | CHF only (F-7) | |
| B-27 | Results, scores, kinds of shooting, time and duration | Never | A remark is enough (F-18, F-19) | |
| B-28 | Reloading (components, loads) | Never | He does not reload (F-8) | |
| B-29 | A storage-place field | Never | Decided against (F-12); it would be the most sensitive field | |
| B-30 | Rounding of settlements to 5 Rappen; splits by typed weights | Never | Exact Rappen (F-27); by shots or equal (F-25) | |
| B-31 | Link previews, price scraping, shop integration | Never | Third-party requests that tell a shop what the user owns | |
| B-32 | Public or visitor pages, share links without sign-in | Never | Signed-in users only | |
| B-33 | E-mail, push or SMS from the server | Never | No mail server, no third party; hints appear in the app | |
| B-34 | A legal register or advice on what the law requires | Never | Not what the app is for; wrong advice would hurt | |
| B-35 | Ballistics calculator | Never | Good apps exist; no link to the inventory | |
