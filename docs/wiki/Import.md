# Import

Kalibri takes the inventory, the ammunition and the shooting history from a spreadsheet, so they need not be typed
again: start page →
**Import**. The wizard is made for the desktop but works on a phone too.

What it reads: `.xlsx` (Excel, LibreOffice, Numbers export) and `.csv` (separated by `;`, `,` or tabs, UTF-8 or
Windows-1252), at most 10 MB, 20 sheets and 20 000 rows. Not `.xls`: save the file as `.xlsx` first. The file is read
in the server's memory and never stored; it is forgotten after 30 minutes at most. Nothing is
written until you press **Importieren**, and every import can be undone afterwards.

Try it once with the example file of the repository, an invented inventory with the structure of a real one:
[kalibri-beispiel.xlsx](https://github.com/madotha/kalibri/blob/main/testdata/import/kalibri-beispiel.xlsx).

## The steps

The wizard asks for your sign-in again first (as for an export): the file may hold serial numbers.

| Step | What you do | What Kalibri does |
|---|---|---|
| Datei | Choose the file | Lists the sheets, and below the earlier imports |
| Blätter | Say what each sheet is: Inventar, Munition, Schiessen (Verbrauch), or skip it | Proposes it from the sheet's name and headers; finds the header row within the first 20 rows |
| Spalten | Check which column is which field | Pre-filled for known headers; other columns are skipped or added to the description |
| Listen | For every new Art, Unterklasse, Hersteller, Kaliber, Kaufort, Ort and Anlage: use an existing entry or create it | Proposes matches: "GLOCK" is "Glock", "9mm Para/Luger" is the calibre "9mm Luger" (and keeps the spelling as an alias) |
| Produkte und Nummern | Only for ammunition: check the products (brand, calibre, description) and resolve numbers that appear twice in one product | Treats "FMJ 124gr" and "FMJ 124 GR" as one product; a box number used twice blocks the import until one box gets a new number, goes to another product or is left out |
| Waffen und Munition | Only for usage rows: say for each weapon whether it is one of yours, a new one (also as a borrowed weapon) or a foreign one, and check the ammunition | Proposes the weapon it finds by own label, serial number or maker and model; a weapon it cannot find stays a foreign weapon unless you choose otherwise. Ammunition is matched to a product by brand, calibre and description, else kept as foreign ammunition |
| Vorschau | Read every row with what will be created, the warnings and the errors; leave out rows | Writes nothing. A row with an error must be left out or fixed in the file |
| Ergebnis | Press **Importieren** | Writes everything at once, or nothing; shows what was created |

## What is kept, and how

Inventar: one item per row. Empty fields (serial number, price, link) stay empty; a purchase date in the future is a
warning, not an error. A serial number that is in the inventory already, or on two rows, is pointed out but imported.
Accessories are imported as items of the Art "Zubehör" but not assigned to a weapon (the sheet does not say to which):
they show as the open task "Zubehör zuordnen" on the overview.

Munition: one box per row. **The box numbers of the file are kept** as they are; rows without a number get the next
free numbers of their product. Afterwards each product continues after its own highest number. Boxes of the same
purchase date and Kaufort are one purchase. "Verschleiss" becomes one booking ("opening") on the purchase date, so the
stock is what the sheet says is left. A price of "-" or an empty one is unknown; a price per round without a total
gives the price of the box.

Schiessen (Verbrauch): the rows of one date, Ort and Anlage become one session, with a line per row. **No stock is
booked**: the Munition sheet already says what is left in each box, so the boxes stay as they are, also when you
edit such a session later. The shots count for the weapons' round counts. A weapon created here is marked
"zu ergänzen" (an open task on the overview) until you open and save it once.

Preparing a usage sheet: one row per weapon and ammunition of a day, with a header row. Kalibri knows these headers
(as the export writes them): **Datum** and **Verbrauch** (the shots) are needed; **Hersteller**, **Modell**,
**Seriennummer** or **Eigenes Kürzel** name the weapon (empty: no weapon); **Grösse** is the calibre, **Marke** and
**Beschreibung** the ammunition; **Ort** and **Anlage** where; **Bemerkung** a remark on the line. Optional:
**Defekt** (rounds that did not fire) with **Ursache**, **Ungefähr** ("ja" or "x"; a remark that starts with "ca."
does the same) and **Bemerkung zum Schiessen**. Import it together with the Inventar and Munition sheets or after
them, so the weapons and products are found.

Any sheet: text that starts like a formula is imported as text, never calculated.

Importing the same file again: rows that an earlier import brought in already are marked "schon importiert" and left
out, unless you take them again in the preview.

## Undo

The step Datei lists every import with **Import rückgängig machen**. It deletes exactly what that import created:
items, products, purchases, boxes with their bookings, sessions with their lines, new list entries (also places and
facilities) and the calibre spellings it recorded. It is refused once something of the import was changed or used
since (an edited item or session, a booking on a box, an item typed by hand with a manufacturer the import created,
a session typed by hand at an imported place, a later import that uses its entries): undo the later import first, or
change the rows by hand. Box numbers an import gave in an existing product stay given.

## Afterwards

Look through the overview: assign the accessories to their weapons, add prices where the sheet had none, and set the
low-stock threshold of the calibres you shoot most (Listen → Kaliber). The spreadsheet can then be put away; an
export gives the data back as `.xlsx` with the old sheets' columns at any time (start page → Export); the export of
the sessions ("Schiessen") can be read back by the import.
