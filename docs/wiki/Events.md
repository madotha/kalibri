# Events and settlements

An event is a day at the range with several people whose costs are split: ammunition, range rent, preparation and
cleaning, anything else. The app speaks German or English; the German labels are given here.

## A new event

"Anlässe" on the start page, then "Neuer Anlass": name, date, place and facility, and the participants. You are always
one of them ("Ich"). Names of earlier events are offered while you type. The order of the list is the order of the
columns. A facility with an hourly rate brings a "Standmiete" line with it.

## The shots

"Schiessen erfassen" on the event's page. Each row is a weapon and an ammunition, with the shots of each participant.
The rounds are booked out of your boxes like those of every session.

- On the computer the rows are a table: one column per participant. Tab moves on, Enter adds a row with the same
  weapon, the arrows move between cells, Alt+V shows the defective rounds, Alt+Shift+Delete removes a row, and
  Ctrl+Enter (⌘+Enter) saves.
- On the phone each row is a card with a stepper per participant.
- "Schachtel" is "automatisch" (oldest first), or one box for the whole row.
- Defective rounds are typed per participant and paid like the other rounds; they are not shots, so they do not count
  when a cost is split by shots. See [Shooting sessions](Sessions.md).
- For ammunition that is not from your stock, type what each participant paid under "Preis"; it goes to that person.

## The costs

- **Material bereitstellen / Reinigung**: one amount per weapon of yours that was used, filled in from the weapon and
  changeable for this event. The sum is split by shots. With "Mich einbeziehen" off, your own shots do not count and
  the others carry the whole amount.
- **Dienstleistungen** and **Sonstiges**: description, quantity and rate, split "nach Schüssen", "gleichmässig" among
  those ticked, or as an amount typed per person.
- **Boxes without a price** count 0 until you type a price. It applies to this event only.

The settlement below the form follows what you type ("Vorschau") and shows the server's numbers after "Speichern". The
amounts of a line always add up to the line, to the Rappen, so the "Kontrollsumme" is 0.00. A line that nobody would
carry (split by shots with no shots, or nobody ticked) is marked; choose another split.

![The settlement of an event on the computer: a column per participant (demo data)](images/event.png)

## Finalising and paying

"Abschliessen" freezes the settlement: a later price correction does not change it, and the event and its sessions can
no longer be edited. It is refused while something is missing (a line nobody carries, rounds without a box).
"Wieder öffnen" discards the frozen settlement.

For each participant:

- "Text kopieren" copies a short statement for a chat. Where the browser gives no clipboard (plain `http://` at a
  private address), the text is shown to select and copy.
- "bezahlt" notes that the money has arrived. The event shows "offen: 2 von 3" until everyone has paid; the start page
  lists it among the open tasks.

## Deleting

A draft without sessions can be deleted: it goes to the trash for 30 days. Delete an event's sessions first.

## Export

Start page → Export. "Alles (JSON)" holds every event with its participants, costs and, once finalised, the frozen
settlement, also those in the trash. The table "Schiessen" (XLSX or CSV) names the event and the participant of each
line. The names of participants are in both files, with or without the sensitive fields: keep them as carefully as
the rest. Neither file can be read back as an event; to restore an installation use the [backup](Backups.md).
