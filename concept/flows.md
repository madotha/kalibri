# Flows

The core flows step by step. The phone is for the range, the PC for inventory, long sessions, settlement and
import; every flow works on both, with one thumb on a 360 px wide screen and with the keyboard on a desktop.
Screens are drawn in [design/](design/).

## 1. Rules for every screen

| Rule | Detail |
|---|---|
| Targets | 44 × 44 px at least, also for steppers and chips; checked by a test helper |
| Inputs | 16 px font at least (no zoom on iOS); numeric keypad for counts (`inputmode="numeric"`), decimal keypad for money |
| Navigation | Phone: bottom bar with Übersicht, Inventar, Munition, Schiessen, Mehr; a "+" button on every list. Desktop: side bar |
| Refresh | Pulling down on a list or the overview reloads it, also in the installed PWA (R-51). Not inside an open form or picker, where it could be mistaken for scrolling |
| Pickers | Last used first, then the rest by name; typing filters; an entry that does not exist is created from the picker ("+ Neuer Hersteller «…»") |
| Numbers | Stepper with −/+ and direct typing; quick chips for typical values (box sizes 20, 25, 50; shots 5, 10, 25, 50) |
| Saving | One primary button, fixed at the bottom on the phone; after saving, a toast with "Rückgängig" where undo is possible |
| Drafts | A form that was started is kept on the device until saved or discarded: a lost connection, a reload, a refresh or a locked phone loses nothing (R-54). A draft never holds a serial number or a private note |
| Desktop | Every form is usable with the keyboard alone: Tab order, Enter saves a row, type-ahead in pickers |
| Sensitive values | Masked ("••••••") until tapped; hidden again after 30 seconds or when the page is left |
| Language and formats | German or English per user; `1'234.50`, `26.12.2026`, CHF; the decimal keypad accepts comma and point |
| Errors | Next to the field, in words; nothing is lost when the server refuses |
| Empty states | Every empty list says what belongs there and has the button to add the first entry |

## 2. Buying ammunition: N boxes at once

Goal: ten identical boxes in under 30 seconds. Covers R-06 to R-08, R-24 to R-26.

| # | Step | The app |
|---|---|---|
| 1 | Munition → "+" → "Kauf erfassen" | Opens the purchase form with today's date and the last vendor |
| 2 | Pick the product (search by brand, calibre, description) | Fills rounds per box, price, article number and link from the product; shows "Nächste Nummer: #65" |
| 2a | The product does not exist: "+ Neues Produkt" | Short form: Art, calibre, brand, description, rounds per box; calibre and brand are pickers that create on the fly. Its first box gets #1 |
| 3 | Set "Anzahl Schachteln" (stepper, default 1) | Shows the numbers that will be given: "#65 bis #74" |
| 4 | Check rounds per box and the price; toggle "pro Schachtel" / "pro Schuss" / "Total für alle" | Calculates the other values live; "Preis unbekannt" leaves it empty |
| 5 | Optional: "Weiteres Produkt" adds another line to the same purchase; vendor, date, shipping, remark, lot number | |
| 6 | "Speichern" | One transaction: purchase, boxes, numbers. Result screen lists the boxes with their numbers in large type, to write them on the boxes by hand |
| 7 | Optional on the result screen: change a number, mark a box as already opened with rounds used | A used count creates an `opening` movement |

Edge cases:
- A number typed by hand that the product has already: refused with the box that has it.
- Two devices saving at once: the product row is locked, both get different numbers.
- A box bought used or partly empty: `rounds_initial` is what the full box holds, step 7 books what is missing.
- Bolts and arrows: the same flow; a "box" is the pack as bought.

The API (M1.8): `POST /api/v1/ammo/purchases` saves step 6 and answers the result screen (the purchase with its
boxes and numbers, also `GET /api/v1/ammo/purchases/{id}`); step 7 is `PUT /api/v1/ammo/boxes/{id}` (the number) and
an `opening` movement (`POST /api/v1/ammo/boxes/{id}/movements`). "Weiteres Produkt" is another line; two lines of
the same product get consecutive numbers one after the other. "Total für alle" is split over the boxes by largest
remainder, the earlier numbers first.

Built in M1.9 (pages under Munition, until the bottom bar comes the start page has the button "Munition"):
- Stock view: calibre (rounds, boxes, value, boxes without price, "Wenig Bestand"), product, box. "angebrochen" marks
  an open box; "älteste" the box bought first (then the lowest number) of a product with more than one box with rounds
  left. "Leere zeigen" adds empty boxes and products without stock. In discreet mode money and the totals per calibre
  and product are hidden; the rounds left in a box stay, the pages could not be used without them.
- Low stock (M2.6): the mark has an icon and names the minimum ("Wenig Bestand · unter 200"; in discreet mode
  without the number), the same on the overview. "Mindestbestand" under each calibre opens that calibre in the lists,
  where the minimum is set or removed. A calibre with a minimum is listed also without a box, with 0 rounds.
- Purchase form: the last vendor is that of the box recorded last. Picking a product fills rounds per box, price,
  article number and link. Switching "pro Schachtel / pro Schuss / Total für alle" converts what is typed. An empty
  price or "Preis unbekannt" is unknown. Lot number, article number, link and a remark on the boxes are under
  "Weitere Angaben". "+ Neues Produkt" is a button that shows the product form in place; the purchase is kept.
- Result screen: a tap on a number opens another number and "Schon verschossen" (the `opening` movement), with a link
  to the box.
- Box page: "Abbuchen" (with a direction for "Korrektur"), "Bearbeiten", "Löschen" (trash, "Rückgängig" on the stock
  view). Product page: "Kauf erfassen", "Inventur", "Bearbeiten", "Zusammenführen", "Löschen".

## 3. Logging a session

Covers R-11 to R-14, R-27 to R-31, R-52, R-54.

### 3.1 On the phone, at the range

Goal: three weapons in under 60 seconds.

| # | Step | The app |
|---|---|---|
| 1 | Schiessen → "+" (also the big button on the overview) | New session with today's date, the last place and facility; "Wie letztes Mal" copies the lines of the last session there, with empty counts |
| 2 | Add a line: pick the weapon | Active items of kind "shooting", own and borrowed ("Leihwaffe" badge), last used first. "Fremdwaffe" opens a text field for a one-off weapon |
| 3 | Pick the ammunition | First the products in stock that fit the weapon's calibres (own calibre, then accepted ones), each with its stock ("320 Schuss, 7 Schachteln"); then the other products; last "Fremdmunition" (text for brand and description, calibre pre-filled from the weapon, the weapon's calibres first in its list) |
| 4 | Type the shots (stepper, chips, or "ganze Schachtel") | Shows from which boxes the rounds will be taken: "#64 (20 von 20), #65 (10 von 50)", oldest first, open boxes before sealed ones |
| 5 | Optional per line: "Schachteln wählen" | List of the boxes of that product with remaining rounds; the user sets the count per box; the sum must match the line. Choosing a newer box while an older one has rounds left shows a hint ("#61 ist älter") and never blocks |
| 6 | Optional per line: "ungefähr", "Defekte Munition" (how many rounds did not fire or could not be used, and the cause, empty = "Ursache unbekannt"), remark (also for malfunctions of the weapon); for reusable ammunition "verloren oder defekt" instead of consumed | Defective rounds leave the stock with the line and cost like fired ones, but are no shots of the weapon; the boxes shown include them |
| 7 | Repeat 2 to 6; a line can be duplicated (same weapon, other ammunition) | Running total of shots and cost at the bottom |
| 8 | "Speichern" | One transaction: session, lines, movements. Toast: "3 Zeilen, 289 Schuss, CHF 74.20 gebucht" |

Built in M2.3 (`/sessions`, start page → "Schiessen erfassen" or "Schiessen"): the list, the form (also for editing)
and the page of one session with the boxes each line took, "Bearbeiten" and "In den Papierkorb" ("Rückgängig" on the
list; the trash page restores or deletes for good). "Ganze Schachtel" sets the shots to the product's rounds per box.
"Wie letztes Mal" is offered while nothing is typed. The shortage of 3.3 shows on the line and is asked about when
saving. The preview computes with the same rules as the server, so it shows what will be booked. The overview lists
the last sessions and, for each session with unallocated rounds, an open task that leads to its edit page (M2.8).

Without a connection the draft stays on the phone; "Speichern" says so and works when the connection is back. There
is no offline booking and no sync: what was not typed at the range is typed at home.

### 3.2 On the desktop, many lines quickly

For long sessions and for catching up at home. The same form, drawn as a table: `/sessions/new` and
`/sessions/<id>/edit` show the table in a window of 64 rem (1024 px) or more, cards below. The width decides, not the
device; the draft is the same, so a window that changes its width keeps what is typed.

| # | Step | The app |
|---|---|---|
| 1 | Schiessen → "+": date, place, facility in one row | The focus starts on the date, which accepts `26.12.` (the last such day, never a future one), `26.12.26` and `26.12.2026`; arrow up and down change the day. Place and facility with type-ahead |
| 2 | Type a row: weapon, ammunition, shots, remark; Tab moves on, Enter adds the next row | Weapon and ammunition complete from a few letters, Tab takes the match; the next row starts with the weapon of the row above (alone, it is not saved); the boxes that will be used show at the end of the row |
| 3 | Optional per row: a key opens "Schachteln wählen", another toggles "ungefähr", another shows "defekt" | Alt+S opens the boxes below the row (Escape closes), Alt+C marks "ungefähr", Alt+V shows the count of defective rounds under the shots (focused) and their cause under the remark (Tab: remark, cause), Alt+Shift+Delete removes the row. The keys are written above the table |
| 4 | Ctrl+Enter saves; "Speichern und nächstes Schiessen" keeps place and facility for the next date | Also Ctrl+Shift+Enter. The date stays filled in and marked, to type the next one or step on from it. Only for a new session. ⌘ works like Ctrl |

Arrows move between the cells: up and down in the column, left and right from the end of a field or when all of it is
marked (as after moving in). Enter in a row that is not the last goes one down, Shift+Enter one up. An open list takes
the arrows and Enter; it opens on typing or with Alt and arrow down. Enter never saves by itself.

Twenty rows are typed without touching the mouse. Pasting rows from a spreadsheet is not part of it (that is the
import). Built in M2.4; the table (`lib/ui/EditableTable.svelte`, an ARIA grid) is made to serve later desktop entry
too.

### 3.3 Edge cases

| Case | Behaviour |
|---|---|
| More shots than the stock of that product | The form says so and offers: lower the count, book what is there and keep the rest as "nicht zugeordnet" (an open task on the overview), or switch the rest to foreign ammunition |
| The ammunition does not fit the weapon's calibres | A hint, no block; for foreign ammunition by the calibre named for it. No hint when no calibre is named or the weapon has none |
| A friend shot part of the box in his own gun | A second line with "Fremdwaffe" and the same ammunition: stock is booked, no weapon of the inventory is counted |
| A borrowed weapon | Like an own one: booked and counted; it is not part of any value |
| Count not known exactly | "ungefähr" on the line; a later stock count corrects the box with an adjustment |
| Defective rounds | In the session: "Defekte Munition" on the line, with an optional cause; they leave the stock with the line but are no shots. Outside a session (found in the box): booked out of the box with the reason "defekt" and the cause in "Ursache (optional)" (box page). The product page lists both with their dates and causes, so a bad batch shows |
| Editing a saved session | Movements are reversed and booked again; if a box was emptied by a later session in the meantime, the difference becomes "nicht zugeordnet" |
| Saving twice (double tap, retry after a timeout) | The draft's ID makes the second save a no-op |
| The session belongs to an event | See 4: each line also has a participant |

After saving, the weapon's page shows the new round count, and the ammunition overview the new stock.

## 4. Event and settlement

Goal: the existing settlement sheet without formulas; mostly done at the PC. Covers R-15, R-32 to R-38, R-53, R-55.

| # | Step | The app |
|---|---|---|
| 1 | Mehr → Anlässe → "+": name, date, place, facility | New event in state "Entwurf" |
| 2 | Type the participants' names | Completes from names of earlier events; the user is always part of it ("Ich"); the order is the column order |
| 3 | "Schiessen erfassen": like flow 3, with a participant per line | Desktop: the matrix of the old sheet, a row per weapon and ammunition (and box, when one is named; else the app chooses) and participants as columns, typed like the table of flow 3.2. Phone: per weapon and ammunition one card with a stepper per participant. The boxes are booked as in flow 3 |
| 4 | Section "Material bereitstellen / Reinigung" | Filled by the app: one row per weapon of the inventory used at the event, with its default amount; each amount can be changed for this event. Switch "mich einbeziehen" (on by default): off means the user's own shots do not count and the others carry the whole amount |
| 5 | Section "Dienstleistungen": "Standmiete" and similar: description, quantity, rate, split | A facility with a rate pre-fills "Standmiete". Split: "nach Schüssen" (default) or "gleichmässig" with a tick per participant |
| 6 | Section "Sonstiges": any other cost, split the same ways or as amounts typed per participant | |
| 7 | Read the result | Table: lines × participants, Zwischentotal per section, Total per participant, Kontrollsumme 0.00. Boxes without price are flagged with a field to type one |
| 8 | "Abschliessen" | Freezes the event (snapshot). Per participant a button "Text kopieren": a short statement for a chat, with the sections and the total |
| 9 | Tick "bezahlt" per participant when the money has arrived | The event shows "offen: 2 von 3" until all are ticked |

The copied text, for example:

```
Schiessen 12.09.2026, Schiessanlage Beispiel
Alex: 56 Schuss
Munition            CHF  35.39
Standmiete          CHF  60.00
Material/Reinigung  CHF  26.09
Total               CHF 121.48
```

Edge cases:
- Nobody with a weight shot and a line is split "nach Schüssen" (also: "mich einbeziehen" off and only the user
  shot): the line asks for another split.
- A participant with lines cannot be removed; the lines are reassigned first.
- Reopening a final event: confirmation; the snapshot is discarded, "bezahlt" ticks stay.
- An event without settlement (only to group sessions) is fine: steps 4 to 9 are skipped.
- A print view and an XLSX of a settlement are not built (Later, on request).

Built in M3.3: the event is one page (details, participants, shots, preparation, services, other, boxes without
price, settlement) with one "Speichern"; the shots are on their own page. "Text kopieren" and "bezahlt" are on the
final event. Where the clipboard is not available, the text is shown to be copied by hand. A phone shows the
settlement as one card per participant.

## 5. Inventory

### 5.1 Adding an item (R-01 to R-05, R-16 to R-20, R-52)

| # | Step | The app |
|---|---|---|
| 1 | Inventar → "+" | Form in two parts: "Was" and "Kauf" |
| 2 | Art, Unterklasse, Hersteller, Modell; for a shooting item the calibre(s) | Pickers create on the fly; the Art decides which fields show (no calibre for a knife) |
| 3 | Seriennummer, description, quantity | A serial number that exists already gives a hint with a link to the other item |
| 4 | For a weapon, optional: "Leihwaffe" with the lender; starting round count or "Vorgeschichte unbekannt"; default amount for preparation | "Leihwaffe" hides the purchase part except the date ("seit") |
| 5 | For an accessory, optional: "Zugeordnet zu" with a weapon | Creates the assignment from the purchase date or today |
| 6 | Kauf: date, vendor, list price, paid price, link, article number | All optional |
| 7 | "Speichern"; "Speichern und nächster" keeps Art, vendor and date for the next one | |

Built in M1.6: the two parts are two sections of one page, "Was" and "Kauf" ("Leihe" for a borrowed item); the
buttons "Speichern", "Speichern und nächster" (new items only) and "Abbrechen" stay at the bottom of the screen.
"Speichern" opens the item's page. The Art is picked, not made from the picker (a new Art needs its behaviour: Listen);
Unterklasse, Hersteller, Kaliber and Kaufort are made from their pickers. "Leihwaffe" is offered for an Art that
behaves as a weapon. "Zugeordnet zu" came with M1.7. A save that meets a change made elsewhere meanwhile
(`409 version_conflict`) says so and keeps what was typed: "Gespeicherte Fassung laden" or "Meine Eingaben behalten"
(the next "Speichern" then replaces the other change, knowingly). Until the bottom bar comes, the start page has the
button "Inventar".

### 5.2 The list (R-04)

Search over manufacturer, model, description and label (never over the encrypted fields on the server; the serial
number is found by typing it completely, through its keyed hash). Filter by Art, Unterklasse, calibre, status.
Grouping by Art, with "Leihwaffen" and "Archiv" as groups of their own. Footer: count and sum of paid prices of the
own, active items shown. Sorting by name, purchase date, price, last used, round count. A weapon's row shows how
many accessories are assigned, and, when sorted by one of the last two, when it was last used or its count.

Built in M1.6: search, filters (Art, Unterklasse once an Art is chosen, Kaliber, "Zeigen": Aktiv, Aktiv und Archiv,
Nur Archiv) and sorting by name, purchase date and price; last used and round count joined with M2.5 (within the
groups, newest and highest first), the count of accessories came with M1.7. The search and filters are not kept (memory only). Totals: "Eigene, aktive Gegenstände" with
the sum paid, those without a paid price, and "Nicht mitgezählt: Leihwaffen N, Archiv N". "Löschen" on an item's page
asks first, moves it to the trash and offers "Rückgängig" on the list.

Built in M1.14, the trash page (start page → Papierkorb): the items, ammunition boxes and sessions deleted in the last 30 days,
the last deleted first, each with "Wiederherstellen" and "Endgültig löschen", and "Papierkorb leeren". Deleting for
good asks once more on the page, then for the step-up when the last full sign-in is older than 10 minutes.

### 5.3 Accessories on a weapon (R-05)

On the weapon's page the section "Zubehör" lists what is assigned now, with the value as configured, and has
"Zubehör zuordnen" (picker over free accessories, or "+ Neues Zubehör"). On an accessory's page: "Zugeordnet zu"
with "ändern" (pick another weapon; the old assignment ends that day) and "entfernen". The dates are stored; a view
of the history comes later.

Built in M4.2: the pages of a weapon and of an accessory have "Verlauf der Zuordnungen", newest first: the other
item (a link), from and to (or "seit"), the shots in that time and the remark, with the rule for the day below. An
accessory's page also has "Verwendung" (5.4) with the count since its first assignment. Disposed items keep their
history; discreet mode hides the counts.

Built in M1.7: assigning, moving and removing ask for the day (today unless changed), assigning also for an optional
remark. "+ Neues Zubehör" opens the form with the Art "Zubehör" and the weapon chosen, and returns to the weapon.
The open task "Zubehör zuordnen (N)" stands on the overview (M1.14) and above the inventory list, and narrows the
list to the free accessories (without the number in discreet mode; the overview's link opens the list so). A weapon's row says "Zubehör: N".

### 5.4 Disposing of an item (R-41)

"Veräussern" on the item: kind (sold, given, returned for a borrowed weapon, handed in, destroyed, lost, stolen),
date, price, buyer, remark. Buyer and remark are stored encrypted. The item moves to "Archiv", keeps its sessions
and its page, and leaves every picker. Assigned accessories are asked about: go with it, or stay (their assignment
ends on that date). "Rückgängig" restores it.

The question about accessories (M1.7) is one tick per assigned accessory, "Geht mit", off at first: nothing leaves
the inventory unless it is ticked. For "Zurückgegeben" only borrowed ones are offered. A disposal that meets a change made meanwhile loads the
item again and asks to dispose of it once more.

### 5.5 Stock count (Inventur)

Munition → a product → "Inventur": the boxes with their remaining rounds as steppers; the user types what is
really in them; "Speichern" books one adjustment per changed box with the reason "Inventur". A box can also be
booked out alone: "verschenkt/verkauft", "defekt", "verloren". For "defekt" the remark is "Ursache (optional)"; empty
means unknown.

The API (M1.8): `POST /api/v1/ammo/types/{id}/stock-count` with each box's count as shown and as counted: all
adjustments or none, `409 stock_changed` when a box changed since the page was loaded. Booking out alone is a
movement `given`, `defective` or `lost`.

Built in M1.9: one stepper per box, starting at what is recorded ("Leere zeigen" adds empty boxes); only changed
counts are sent. After `stock_changed` the new numbers are shown beside what was typed, and the next "Speichern"
books it. The count is kept as a draft, with what the page showed for each typed box.

### 5.4 How much a weapon was used (R-12, R-56)

The page of a weapon (also a borrowed or disposed one) has the section "Verwendung": the count ("N Schuss", with
"ca." when a counted line is "ungefähr"; with an unknown history "N Schuss seit Erfassung (Vorgeschichte
unbekannt)"), what is known from before the app, "Zuletzt benutzt am", a table of the shots per year and month and
the sessions, newest first, each a link to the session (the first 10, the rest on a tap). Discreet mode hides the
counts. Built in M2.5. Since M4.2 an accessory has the section too: the shots of the weapons it was on while it was
on them ([data-model.md](data-model.md) 3), and inventory list sorting by use shows its numbers like a weapon's.

## 6. Import of the existing file (R-39)

Desktop flow. Step-up sign-in first, because it writes a lot at once. The real file (a few dozen items, a few hundred boxes and
usage rows) is imported only on the friend's own instance; development uses generated, invented files with the
same structure and oddities.

| # | Step | The app |
|---|---|---|
| 1 | Mehr → Import → choose the file (`.xlsx`) | Reads it on the server in memory (never stored), lists the sheets with their headers |
| 2 | Say what each sheet is: Inventar, Munition, Schiessdaten, or "überspringen" | Guessed from the headers of the known sheets ("Weapons & Tools", "Amunation", "Waffen Verbrauch") |
| 3 | Map the columns to fields | Pre-filled for the known headers; unknown columns can go into the remark or be skipped |
| 4 | Resolve the lists: each new value of Art, Unterklasse, Hersteller, Kaliber, Kaufort, Ort and Anlage is created, or mapped to an existing entry | Calibres: similar spellings are proposed as aliases of one calibre ("9mm Para/Luger" = "9mm Luger"); brands by their key ("GLOCK" = "Glock"); rows of an accessory Unterklasse under another Art (a suppressor under Schusswaffe) are proposed for the Art "Zubehör" |
| 5 | Resolve the products: the distinct combinations of brand, calibre and description, with their box numbers | Descriptions that differ only in case, spaces or punctuation are proposed as one product; the user confirms or splits. **A number that appears twice within one product is listed here** and must be resolved: renumber one box, or keep them as two products |
| 6 | Preview: every row with what will be created, warnings and errors | Nothing is written yet |
| 7 | "Importieren" | One transaction per file, recorded as an import batch |
| 8 | Result with counts and the link "Import rückgängig machen" | Undo deletes exactly the rows of the batch, as long as none was changed or used since |

Rules per sheet:

| Sheet | Rule |
|---|---|
| Inventar | One item per row. Empty serial number, price, link: stay empty. A date in the future gives a warning, not an error. Accessories are imported as items and are not assigned to a weapon (the sheet does not say to which); they show as the open task "Zubehör zuordnen" |
| Munition | One box per row; the product comes from step 5. `InvNr` is kept as it is, although the old numbers were counted per brand and calibre; rows without a number get the next free numbers of their product in the order of purchase date, then row. Afterwards each product continues after its own highest number. (The database records every number a product has given and keeps
`next_box_no` past it, M1.8: boxes written with their sheet numbers need no step of their own for that.) Verschleiss becomes one `opening` movement. A price of "-" or empty is "unknown"; a price per piece without total is multiplied by Stück |
| Schiessdaten | Rows with the same date, Ort and Anlage become one session. The weapon is matched by manufacturer, model and serial number: found, or the user chooses per distinct weapon "anlegen" (a new item marked "zu ergänzen"), "als Leihwaffe anlegen", "zuordnen" or "als Fremdwaffe". The ammunition is matched to a product, else kept as foreign ammunition text. **These lines do not book stock** (`books_stock = false`): the Munition sheet already holds the used rounds per box |
| Any | Text that starts like a formula is imported as text. A file with more than 20 000 rows or 10 MB is refused |

Re-importing the same file: rows that are identical to rows of an earlier batch are flagged "schon importiert" and
skipped by default.

The settlement sheets are not imported; they stay in Excel.

Built in M1.11 (the engine; the rules of Munition come in M1.12, the pages in M1.13, Schiessdaten in M2.7):

- The API (`/api/v1/import`, the upload, preview and commit after the step-up): upload the file (`.xlsx`, or a
  `.csv` with `;`, `,` or tab, UTF-8 or Windows-1252), which answers the sheets with the proposed header row
  (the row with most known headers within the first 20), kind and fields; then preview and commit with the same
  plan: per sheet its kind, header row, columns and the rows to leave out or to import again, and per list
  value the choice "use this entry" or "create" (with the kind of a new category or vendor). The preview shows
  every row with its status (new, schon importiert, left out, error), its values (serial numbers only as "has a
  value") and its problems, and every list value with what the commit does with it. A row with an error blocks the
  commit until it is left out.
- The sheet kind of M1.11 is Inventar, with the checks of a typed item; Munition (M1.12: a kind of its own),
  Schiessdaten and the settlement sheets are recognised by name and proposed as "überspringen". Columns without a field are skipped; Bemerkung and
  unknown columns mapped to the remark are added to the description as "Header: value".
- Lists: a value is matched by its key (a calibre also by its aliases, a subcategory within its category); every
  value without a match is proposed as new, spelled as in its first row. The lists of a new inventory are seeded at
  the upload, so the preview writes nothing at all.
- "Schon importiert": a row whose fingerprint (kind, header names and values, independent of the order of the
  columns and the spelling of the headers) is that of a row of an earlier batch not undone. A file with the same
  row twice imports it twice once; a third copy later is new.
- Undo is refused (`batch_changed`) when a row of the batch was changed since (also into the trash and back), is
  gone, or is used by a row outside the batch (an item typed by hand with an imported maker, or a later batch). A
  later batch that uses entries of an earlier one is undone first.
- Limits: [security-and-privacy.md](security-and-privacy.md) 4.3, "Decided in M1.11".

Built in M1.12 (the rules of both sheets; API only, the pages come in M1.13):

- Munition ("Amunation", "Munition", "Ammunition") is a sheet kind of its own, recognised by its name or its
  headers (those of the old sheet and of the export). Required: Art (a category of ammunition), Kaliber, Marke,
  Beschreibung, Stück, Kaufdatum.
- Products: brand, calibre and the name key of the description, after the lists are resolved ("9mm Para/Luger"
  and "9mm Luger" are one calibre, "FMJ 124gr" and "FMJ 124 GR" one product, named as in its first row). A product
  of the inventory with the same three is used; a new one gets the Art of its first row and the values of its
  latest box for the next purchase. The preview lists the products with their other spellings, boxes, kept and
  new numbers, the number the next box gets, and the duplicates.
- Numbers: kept as in the file. A number two boxes of one product carry (`duplicate_number`), or that the product
  has given before (`number_given`), is an error of each of those rows; the commit answers `422 products:
  duplicate_numbers` until it is resolved in the plan by `boxes[]`: `renumber` (the box gets the next number of its
  product) or `description` (the box goes to the product of that description, of the same brand and calibre), or
  by leaving the row out. Rows without a number and renumbered ones get the numbers after the product's highest
  one, in the order of purchase date, then sheet and row; gaps are not filled. The database records each number
  when the box is written (M1.8).
- Verschleiss is one `opening` movement on the purchase date; Noch verfügbar is checked against Stück and
  Verschleiss (`mismatch`) or gives the Verschleiss when that is empty; more than Stück is `more_than_box`. Boxes of
  the same purchase date and Kaufort are one purchase. Bemerkung goes into the box's note.
- Prices: "Preis Total" is the box price; empty or a dash (`-`, `–`, `—`) is unknown, also for items. A price per
  piece (to the thousandth) without a total gives the box price through `calc::box_price`; next to a total it is
  not read.
- Lists: the Art of a box is resolved among the ammunition categories. Proposals, taken unless declined in the plan
  (`take_proposal: false`): a calibre spelling that is no name or alias but means exactly one calibre ("9mm
  Luger/Para", "7.5x55", "12/70 Trap") is that calibre, and the spelling is recorded as its alias (`alias: false`:
  not); an Unterklasse of the accessory category named under another Art (`Schalldämpfer` under `Schusswaffe`)
  is used with its rows moved to the accessory category, where they show as "Zubehör zuordnen".
- Inventar: a purchase date in the future is the warning `future_date`; a serial number on more than one row is
  the hint `serial_twice`, one an item of the inventory has `serial_exists` (R-18); both import.
- Undo also deletes the batch's products (with their numbers), purchases, boxes, their `opening` movements and the
  aliases it recorded; it is refused when a box was changed, moved to the trash or had a movement booked since, or
  when a product or purchase of the batch is used outside it. A box the batch added to a product that was there
  before leaves its number given (`next_box_no` stays past it): never given again.
- Not in M1.12: more than one calibre in one cell of the Inventar (stays one value); bullet weight and kind of a
  product (the export's columns are skipped).

Built in M1.13 (the pages, start page → Import; a desktop flow that also works at 360 px and by keyboard):

- One page, one step at a time: Datei, Blätter, Spalten, Listen, Produkte und Nummern (only when boxes are
  imported), Vorschau, Ergebnis. The file step also lists the earlier imports, each with "Import rückgängig
  machen" (asked once more, then the step-up).
- The step-up is asked by the upload, and again by a preview, commit or undo when 10 minutes have passed.
- Columns: the server names the headers of the header row it detected only, so after another header row is typed
  the columns are chosen by their letters. (Rows of the file are not sent to the page otherwise: a row may hold a
  serial number.)
- Listen: one choice per value with the proposal chosen; a declined proposal creates the value. A new category
  takes its behaviour and a new vendor its kind there.
- Produkte und Nummern: every duplicate number with its rows, each to keep, renumber, move to another product
  (by its description) or leave out; it stays on screen once resolved. Spellings taken as one product can be given
  an own description to split them off.
- Vorschau: counts, rows with problems first (else all), 50 at a time; a row can be left out, one imported before
  imported again.
- On the device only the column mapping is kept (kind, header row and field per column, under a fingerprint of the
  sheet names and headers): no cell, list value or description of the file. The same file uploaded again, after the
  upload expired or a reload, starts from it. Saving the import drops it. Leaving the page discards the upload on
  the server.
- When the upload is gone (`404`), the page says so and starts again at the file.

Built in M2.7 (Schiessdaten, API and pages):

- Schiessdaten ("Waffen Verbrauch", "Schiessdaten", "Verbrauch", "Sessions") is a sheet kind of its own,
  recognised by its name or its headers (those of the old sheet and of the export: Datum, Hersteller, Modell,
  Seriennummer, Grösse, Marke, Beschreibung, Verbrauch, Ort, Anlage, Bemerkung; also Eigenes Kürzel, Defekt,
  Ursache, Ungefähr, Bemerkung zum Schiessen). On this sheet "Marke" is the brand of the ammunition, "Grösse" the
  calibre and "Verbrauch" the shots. Required: Datum and Verbrauch.
- Sessions: the rows of one date, Ort and Anlage are one session (more than 200 lines: a second one). Ort and Anlage
  are import lists like the others (an Anlage within its Ort; without an Ort it is an error). A session from the
  import is a session of the past (`history`): its lines never book stock, also after an edit, and the form offers
  no boxes for it.
- Weapons, per distinct weapon of the rows (maker, model, own label, serial number): matched by the own label, else
  by the serial number's keyed hash, else by maker and model (a serial number narrows it down); among the weapons of
  the inventory (not in the trash; disposed ones too) and the items the same import creates. One found: mapped.
  Several: the rows are in error (`weapon_ambiguous`) until one is chosen. None: kept as a foreign weapon with the
  text "Hersteller Modell (Kürzel)", never the serial number. The choice per weapon (`weapons[]` of the plan):
  `map` (to a weapon of the inventory), `create`, `create_borrowed` (a new item of the first category of kind
  "Schusswaffe", or the one chosen, marked "zu ergänzen" with its primary calibre, serial number and label) or
  `foreign`. A maker is created only for a weapon that is created.
- Ammunition, per distinct brand, calibre and description: the product of the inventory or of the same import with
  the same three (without a calibre: brand and description; without a brand: calibre and description), when exactly
  one fits; else foreign ammunition text ("Marke Beschreibung") with its calibre. `ammo[]` of the plan names
  another product, or `null` to keep it foreign.
- Counts: Verbrauch is the shots; Defekt the defective rounds with their Ursache (a cause without Defekt is an
  error); "Ungefähr" (ja, x, ca.) or a Bemerkung that starts with "ca.", "circa", "ungefähr" or "etwa" marks the line
  as approximate. The weapon's round count includes the imported shots (M2.5).
- **No stock is booked**: the lines have `books_stock = false` and no movement; the boxes and their remaining
  rounds stay as the Munition sheet says.
- "Zu ergänzen": an item created from a usage row carries the mark until it is saved once; the start page counts
  them as an open task.
- Undo also deletes the batch's sessions with their lines, and the places and facilities it created; it is refused
  when a session of the batch was edited or moved to the trash since, or when a place or facility of it is used
  outside the batch.
- The pages: Blätter offers "Schiessen (Verbrauch)"; the step "Waffen und Munition" (after the products, only when
  the file has usage rows) shows each weapon with its rows, calibre and whether it has a serial number, and the
  choice "as proposed", "Neu anlegen", "Neu anlegen als Leihwaffe", "Als Fremdwaffe behalten" or "Zuordnen: …" (the
  candidates first; the category of a new weapon when there are several); each ammunition with "as proposed",
  "Als Fremdmunition behalten" or a product. The preview counts the sessions.

## 7. Export (R-40)

Mehr → Export, after a step-up sign-in. Every export is an audit entry.

| Export | Format | Content |
|---|---|---|
| Inventar | CSV, XLSX | One row per item with all fields, serial numbers included (the dialog says so), with the weapon an accessory is assigned to |
| Munition | CSV, XLSX | One row per box, with Stück, Verschleiss, Noch verfügbar, prices: the columns of the old sheet |
| Buchungen | CSV, XLSX | Every movement |
| Schiessdaten | CSV, XLSX | One row per line: the columns of the old sheet plus the boxes used |
| Abrechnung | Text | Per participant, to copy (flow 4); the events are also in the JSON |
| Alles | JSON | Every row of the inventory in a documented format. There is no import of it yet |

Rules: files are made on request and streamed, never kept on the server; `no-store`; text that starts like a
formula is neutralised in CSV and XLSX; the option "ohne sensible Felder" leaves out serial numbers, notes, lenders
and buyers (for an insurance list).

Built in M1.10 (Inventar, Munition, Buchungen, Alles; Schiessdaten came with M2.7, events in the JSON
with M3.4):

- Mehr → Export (start page → Export): the choice "Ohne sensible Felder" (chosen first) or "Mit Seriennummern,
  privaten Notizen, Verleihern und Käufern" (with a warning), the format XLSX or CSV, and one button per file, each
  with what it holds. The step-up dialog asks when the last full sign-in is older than 10 minutes; the file goes to
  the browser's download and the page says its name.
- Inventar: Art, Unterklasse, Hersteller, Modell, Kaliber (all, the primary first), [Seriennummer],
  Beschreibung/Bemerkung, Eigenes Kürzel, Anzahl, Besitz, [Verleiher], Zustand, Katalogpreis, Bezahlter Preis,
  Kaufdatum, Kaufort, Link, Artikelnummer, Schuss vor der Erfassung, Vorgeschichte unbekannt, Material bereitstellen
  / Reinigung, Zugeordnet zu (the weapon as "Hersteller Modell (Kürzel)"), Zugeordnet seit, Status, Veräussert (wie),
  Veräussert am, Verkaufspreis, [Käufer, Bemerkung zur Veräusserung, Private Notizen]; the bracketed columns only
  with the sensitive fields. Disposed items are included, items in the trash are not.
- Munition: Art, Kaliber, Marke, Beschreibung, InvNr, Stück, Verschleiss, Noch verfügbar, Preis Total, Preis pro
  Stück, Kaufdatum, Kaufort, Art. Nr., Link, Bemerkung (the old sheet), then Losnummer, Geschossgewicht (gr),
  Geschossart, Angebrochen am, Leer seit. One row per box, empty ones included, by calibre, brand, product and number.
- Buchungen: Datum, Art, Kaliber, Marke, Beschreibung, InvNr, Schuss (signed), Grund, Bemerkung, in the order booked.
- Alles: one JSON file (`ExportDocument` in `backend/openapi.json`): the lists, items (class A under `sensitive`
  only when asked), assignments, products with every number they gave, purchases, boxes and movements, the
  sessions and their lines, the trash included. From M3.4 also `events` (with the `snapshot` of a final one),
  `event_participants`, `event_prep_rates`, `cost_lines`, `cost_shares` and `event_box_prices`; the names of
  participants are class B and so in the file with and without the sensitive fields.
- Headers, sheet names and file names in the account's language (English: "Items", "Serial number", …). The file
  names are `kalibri-inventar-2026-12-29.xlsx`, `kalibri-munition-…`, `kalibri-buchungen-…`, `kalibri-alles-….json`,
  with `-mit-sensiblen-feldern` when they hold class A.

Built in M2.7 (Schiessdaten):

- Schiessdaten (`POST /api/v1/export/range-sessions`, CSV or XLSX, sheet "Schiessdaten"): one row per line of the
  sessions not in the trash, by date: Datum, Hersteller, Modell, [Seriennummer], Grösse, Marke, Beschreibung,
  Verbrauch, Ort, Anlage, Bemerkung, Eigenes Kürzel, Defekt, Ursache, Ungefähr, Bemerkung zum Schiessen, Schachteln,
  Anlass, Teilnehmer (from M3.4; "Ich" for the user)
  ("#64: 30, #65: 20"). A foreign weapon is in Modell, foreign ammunition in Beschreibung with its calibre in
  Grösse. The serial number only with the sensitive fields; file `kalibri-schiessdaten-….xlsx`.
- The import reads the file back (same headers): the round trip gives the same table. The boxes are not read: an
  imported session books no stock. A CSV neutralises text that starts like a formula with `'`, so such a text comes
  back exactly only through XLSX.

## 8. First run and everyday

| Flow | Steps |
|---|---|
| First run | `docker compose up -d` → the log shows the first password once → sign in as `admin` → choose an own password (an admin may also pick another username here) → set up the second factor → download the recovery kit (keys for data and backups, [security-and-privacy.md](security-and-privacy.md) 3.3) and confirm it is stored → name and language of the instance → optional import → overview. Lost the first password: `kalibri admin reset-password admin` on the host. Built in M0.10: the password step and the name and language step; M0.11: the second-factor step (it comes first after the password and cannot be skipped while the second factor is required); M1.1: the recovery kit step (after the second factor, before the name; no way to skip it: `setup/complete` answers `409 recovery_kit_unconfirmed` until the kit is confirmed); the import joins with M1.13. M0.15 decided that the backup key goes into the one recovery kit of M1.1 instead of a wizard step of its own (O-8): until then the wiki shows it with `sudo cat secrets/backup_identity`. The kit page explains backups in three sentences: "Kalibri saves an encrypted copy of its database every night in the folder `backup/` next to `compose.yaml`. Only the private key in this kit opens these copies, so keep the kit away from the server, in a password manager or on paper. Copy the folder `backup/` to another place now and then: nobody can read it there without the key, and without the key you cannot restore it either." |
| Sign-in | Username and password → with a second factor: a code from the authenticator app, or "Wiederherstellungscode verwenden" for a recovery code (each works once); "Zurück" ends the waiting step. Three wrong codes or 5 minutes ask for the password again. While the second factor is required and not set up, the app shows only its set-up (and sign-out and the password change) |
| Second factor (Übersicht → Sicherheit) | Status and recovery codes left; set up (QR code, key to type, link for an app on the same phone → a code from the app → 10 recovery codes shown once); new recovery codes; switch off. Each asks for a step-up when the last full sign-in is older than 10 minutes. An admin also finds the switch "Zwei-Faktor-Anmeldung verlangen" there. Lost phone and codes: `kalibri admin reset-totp <user>` on the host |
| Devices and log (Übersicht → Sicherheit, M4.3) | «Angemeldete Geräte»: each session with device, sign-in and last use, «Dieses Gerät» marked; «Abmelden» on another one, «Alle anderen abmelden». «Protokoll»: the own audit entries, newest first, with time and address, «Ältere Einträge» for the next 50; an admin also sees «Protokoll der Instanz» with who acted |
| Single sign-on | Sign-in page: «Mit {Anbieter} anmelden» → the provider → back in the app, signed in (no Kalibri code: the provider is responsible for the second factor). An identity linked to nobody comes back to the sign-in page with a message (an invitation is the way to an account). Linking (Übersicht → Sicherheit, «{Anbieter} verbinden»): step-up → the provider asks for a new sign-in → back on Sicherheit, «verbunden». Disconnect: confirm → step-up → the account's other devices signed in through the provider are signed out; the last way in cannot be removed. The step-up dialog offers «Mit {Anbieter} bestätigen» when an identity is linked: a new sign-in there, back on Sicherheit, then the action again. Break-glass: an admin sets «Anmeldung mit Passwort: Nur Admins»; the sign-in page then folds the password form behind «Anmeldung für Admins». Provider down: a message on the sign-in page; admins sign in with password and code. `kalibri admin enable-password-login` opens the password form to everyone from the host |
| Invitations (Verwaltung) | Admin: Start → «Verwaltung» → «Einladungen»: optional note «Für wen?» → «Einladung erstellen» (step-up if the last full sign-in is older than 10 minutes) → the link is shown once with «Link kopieren» and, on a phone, «Link teilen»; the admin sends it by messenger. «Offene Einladungen» lists every admin's open links with note, creator and expiry; «Zurückziehen» ends one at once. Built in M0.13 |
| Accepting an invitation | The invited person opens the link → «Einladung» page: who invited and until when → username, optional display name → «Mit {Anbieter} registrieren» (when single sign-on is configured: the provider asks for a new sign-in, back in the app signed in) or password twice → «Konto anlegen» → signed in; with "second factor required" the set-up comes next. A used, revoked or expired link shows one message and «ask for a new link». During break-glass only the provider is offered. A browser that was signed in to another account is signed out of it. Built in M0.13 |
| Users (Verwaltung) | Admin: «Verwaltung» → «Benutzer»: every account with role, sign-in methods and last activity. Per account: «Deaktivieren» (confirm; all its sessions end) / «Aktivieren», «Zum Admin machen» / «Adminrechte entfernen», «Passwort zurücksetzen» (confirm; a one-time password shown once, to hand over safely) and «Zwei-Faktor-Anmeldung zurücksetzen» (confirm). Each asks for the step-up. The last admin cannot be disabled or demoted; another admin's password or second factor is reset only after taking the role. Built in M0.13 |
| Step-up (Anmeldung bestätigen) | An action that needs a fresh sign-in opens a dialog: password, and a code when a second factor is set up → the action runs again; the confirmation lasts 10 minutes |
| Update | `docker compose pull && docker compose up -d`; the app migrates the database itself; the wiki says to take a backup first |
| Overview (Übersicht) | Big button "Schiessen erfassen"; stock per calibre with low-stock marks; open tasks (unallocated rounds, items "zu ergänzen", accessories to assign, open settlements, boxes without price); last sessions; counts and values (hidden in discreet mode). Built in M1.14 as the start page, without what needs sessions and events: open tasks (accessories to assign, calibres low on stock, boxes without price, a closed data key; for an admin a recovery kit not made or not confirmed and the backup key still on the server), stock per calibre with rounds, boxes, value and low mark, own active items per kind with Leihwaffen and Archiv apart, the values (items paid, ammunition left, total), the trash counted; the links to every part below. Discreet mode hides counts and money; pull to refresh. M2.8 added the last five sessions (date, place, shots, defective, cost, "unvollständig" when a box has no price or rounds are unallocated, no cost when nothing came from a box) and a task per session with unallocated rounds; the task "zu ergänzen" opens the inventory narrowed to those items; a new session typed on this device and not saved is a task too |
| Statistik | Start page → «Statistik» (built in M4.1, data-model 7.6): «Zeitraum» (the last 12 months, or a year with sessions). «Kosten»: sessions, shots, of which from the stock, defective, cost and cost per shot of the period ("unvollständig" when a box has no price or rounds are unallocated); columns of the cost per month; the sessions of the period (date, place, shots, cost, per shot; the first 10, the rest on a tap), each a link to it. «Schuss pro Kaliber und Monat»: one small chart per calibre, all on one scale. «Preis pro Schuss je Produkt»: a product picker (the last one bought first) and its points per purchase over time. «Reichweite des Bestands»: per calibre the rounds left, the average per month and how long they last at the pace of the last 12 months. Every chart has a one-sentence description for a screen reader and «Werte als Tabelle» with every value. Phone: one column; desktop (64 rem): two columns of cards. Discreet mode hides the page; pull to refresh keeps the period and product chosen |
| Discreet mode | A switch in the top bar: masks values and totals, shows weapons by label or model only; stays on until switched off |
| Lists (Mehr → Listen, until then the button "Listen" on the start page) | One list at a time: Art (items, ammunition) with their Unterklassen below, calibres with aliases, threshold and accepted calibres, manufacturers, vendors; places ("Orte", since M2.1) with their facilities below, each with its rent per hour. A tap on an entry opens it in place: rename, edit, "Ausblenden", "Zusammenführen mit" (picks the entry that stays, then asks) and "Löschen" (refused while in use). "Neuer Eintrag" and "Neue Unterklasse" add one; a typed form is kept as a draft. Accepted calibres are picked with the picker, which also makes a new calibre |
