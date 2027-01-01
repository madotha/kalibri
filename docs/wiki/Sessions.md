# Shooting sessions

A session is one visit: a date, a place and facility, and a line per weapon and ammunition with the shots. Saving it
takes the rounds out of your boxes in the same step, so there is nothing to book a second time. The app speaks German
or English; the German labels are given here.

## On the phone

"Schiessen erfassen" on the start page opens a new session with today's date and the place and facility of the last
one. "Wie letztes Mal" takes over the weapons and ammunition of the last visit there, with empty counts.

1. Pick the weapon. The last used come first; "Fremdwaffe" takes the name of a weapon that is not yours.
2. Pick the ammunition. Products in stock that fit the weapon's calibres come first; "Fremdmunition" is for rounds
   that are not from your stock (they count for the weapon, but book nothing).
3. Type the shots, or take "Ganze Schachtel". The line shows which boxes the rounds come from: the oldest first, a
   started box before a sealed one. "Schachteln wählen" takes others; the app then points out an older box, and saves
   anyway if you want.
4. "ungefähr" marks a count you are not sure of. "Zeile hinzufügen" adds the next weapon or ammunition.
5. "Speichern".

<img src="images/session.png" width="320" alt="A line of a new session on the phone with the box it takes from (demo data)">

## On the computer

In a window of 1024 px or more the lines are a table for the keyboard. Type the date as `26.12.` (the last such day),
then a row per weapon and ammunition: a few letters pick an entry, Tab moves on.

| Key | What it does |
|---|---|
| Tab | Next field, taking the match |
| Enter | Next row, with the same weapon (Shift+Enter: one up) |
| Arrow keys | Move between cells; in the date, step through the days |
| Alt+S | "Schachteln wählen" for this row (Escape closes) |
| Alt+C | Mark "ungefähr" |
| Alt+V | Defective rounds and their cause |
| Alt+Shift+Delete | Remove the row |
| Ctrl+Enter (⌘+Enter) | Save |
| Ctrl+Shift+Enter | Save and go on to the next session, keeping place and facility |

## Defective rounds

Rounds that did not fire or could not be used go under "Defekte Munition" on their line, with a cause if you know it
(empty: "Ursache unbekannt"). They leave the stock and cost like fired rounds, but are **no shots**: the weapon's round
count does not include them. A product's page lists its defective rounds, so a bad batch shows.

## Not enough in stock

If a line asks for more than the boxes hold, saving asks what to do: lower the count, book what is there and keep the
rest "nicht zugeordnet", or enter the rest as foreign ammunition. Unallocated rounds stay an open task on the start
page. To close it, record the purchase that was missing (Munition → "Kauf erfassen"), then open the task and save the
session again.

## Drafts

A form you started is kept on the device until you save it or tap "Entwurf verwerfen": a locked phone, a reload or a
lost connection loses nothing. Without a connection "Speichern" says so; save when the connection is back. Nothing is
booked before that, and saving twice makes one session. The start page points to a new session that is not saved
yet.

## Looking back, correcting, deleting

- The start page shows the last five sessions with their shots and cost; "Schiessen" lists all of them.
- The cost is what the rounds taken from your boxes cost. "(unvollständig)" means some rounds are not in it: their box
  has no price, or they are unallocated.
- "Bearbeiten" on a session books it again; the lines keep their boxes.
- "In den Papierkorb" gives the rounds back to the boxes at once. For 30 days the session can be restored
  ("Rückgängig", or on the Papierkorb page), which books it again.
- A box that a session took rounds from cannot be deleted; correct it with a booking instead.
- A weapon's page shows its round count and its sessions ("Verwendung").
- An accessory's page shows the same, counted from the weapons it was on while it was assigned to them. Both pages
  list who was on what and when ("Verlauf der Zuordnungen"). The first and the last day of an assignment count; on the
  day an accessory moves, the new weapon counts. Set "Ab" to the real day when you assign, or earlier sessions are
  not counted.
- Cost per shot, shots per calibre and month and the reach of the stock: see [Statistics](Statistics.md).

Sessions of the past can be brought in from a spreadsheet: see [Import](Import.md). Imported sessions book no stock.
