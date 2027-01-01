# Inventory

Weapons, knives, tools and accessories: what you own, what you borrowed, and what is gone. Start page → **Inventar**.
The app speaks German or English; the German labels are given here.

<img src="images/item.png" width="320" alt="The page of a weapon with its masked serial number and its round count (demo data)">

## Adding an item

"Neuer Gegenstand" on the list. The form has two parts:

- **Was**: Art (the kind: weapon, knife, tool, accessory, other), Unterklasse, Hersteller, Modell, calibres for a
  weapon (the first one is the main calibre), your own label ("Eigenes Kürzel"), quantity, Seriennummer, private
  notes.
- **Kauf**: date, Kaufort, list price and paid price, link, article number. All of it is optional.

Manufacturers, calibres, Kaufort and Unterklasse are created from their pickers while you type. "Speichern und
nächster" keeps the Art, Kaufort and date for the next item. A serial number that exists already is pointed out, with
a link to the other item.

For a weapon you can also enter:

- **Leihwaffe** with the name of the lender: a borrowed weapon can be used in sessions but is not part of any value.
- The shots fired before you recorded it, or "Vorgeschichte unbekannt".
- The amount for preparation and cleaning that an [event](Events.md) charges when the weapon is used.

## Serial numbers and private notes

Serial numbers, private notes and the names of lenders and buyers are stored encrypted and shown as "••••••".
"Anzeigen" reveals one value; it is hidden again after 30 seconds, when you leave the page or the app goes into the
background. The list never contains them. To find an item by its serial number, use "Nach Seriennummer suchen" and
type the complete number (spaces, dashes and upper or lower case do not matter). See [Privacy](Privacy.md).

## The list

Search covers manufacturer, model, description and your label. Filter by Art, Unterklasse and calibre, show
"Aktiv", "Aktiv und Archiv" or "Nur Archiv", and sort by name, purchase date, price, last use or round count. Borrowed
weapons and the archive are groups of their own. The totals count only your own, active items.

## Accessories

On a weapon's page, "Zubehör zuordnen" picks a free accessory, "Neues Zubehör" creates one. On an accessory's page,
"Waffe zuordnen", "Ändern" and "Entfernen" do the same from the other side. Each asks for the day, today unless you
change it. Accessories on no weapon are an open task on the start page.

Both pages show "Verlauf der Zuordnungen": who was on what, from when to when, and the shots in that time. An
accessory's page also counts its shots since its first assignment. The first and the last day of an assignment count;
on the day an accessory moves, the new weapon counts. So set "Ab" to the real day, or earlier sessions are not
counted.

## Giving away, selling, deleting

- **Veräussern** for an item that left you: sold, given away, returned (borrowed only), handed in, destroyed, lost or
  stolen, with date, price, buyer and remark. The item moves to the archive and keeps its history; you are asked which
  assigned accessories go with it. "Veräusserung rückgängig machen" brings it back.
- **Löschen** is for entries made by mistake: the item goes to the trash (start page → Papierkorb) and can be
  restored for 30 days. "Endgültig löschen" may ask you to confirm your sign-in.

## Lists

Start page → **Listen** holds the Art and Unterklasse of items and ammunition, manufacturers, Kaufort, calibres and
places. Entries can be renamed, hidden, merged, and deleted while nothing uses them. A calibre can have other
spellings, a minimum stock ("Wenig Bestand unter") and further calibres its weapons also take; a place has facilities,
each with an optional rent per hour.

## Related

[Ammunition](Ammunition.md), [Shooting sessions](Sessions.md), [Import](Import.md) to bring an existing spreadsheet in.
