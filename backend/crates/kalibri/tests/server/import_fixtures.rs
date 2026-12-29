//! The import fixtures (`scripts/make-import-fixtures`, `concept/repo-and-process.md` 1): files
//! with the structure, the size and the oddities of the friend's real file, made of invented
//! data only. Every value here is made up: serial numbers start with `DEMO-`, makers, shops,
//! ranges and persons are invented ("Muster Arms", "Musterwaffen AG", "Schiessanlage
//! Beispiel", "Person 1"). The same code writes the files in `testdata/import/` (the example
//! `make-import-fixtures`) and checks in the tests that the committed files are current.
//!
//! `kalibri-beispiel.xlsx`, like the real workbook:
//!
//! - "Weapons & Tools", 40 items: a title and an empty row above the headers; rows without
//!   serial number, calibre, price or link; the placeholder serial `DEMO-0000` on three rows; a
//!   suppressor under Schusswaffe with calibre and thread in the description; accessories in
//!   the description ("3x Magazin", "mit Zielfernrohr", "mit Lederetui"); one maker written
//!   "MUSTER ARMS" and "Muster Arms"; "9mm Para" next to "9mm Luger"; a purchase date in the
//!   future; a description that starts like a formula; a Kaufort that is a club.
//! - "Amunation", 270 boxes: box numbers counted per brand and calibre (two loads of one brand
//!   and calibre share the numbers); runs of equal rows that differ only in `InvNr`; box sizes 2,
//!   3, 4, 5, 10, 25, 50; crossbow bolts of the size "20 Zoll" (2 of 3 used); "9mm Para/Luger";
//!   a calibre spelled "7.5x55" (an alias of "7.5x55 Swiss"); one description spelled "FMJ 124
//!   GR" next to "FMJ 124gr"; a price "-"; a price per piece without a total; three rows without
//!   a number; one number twice within one product; "Noch verfügbar" and "Preis pro Stück" as
//!   formulas with their saved values.
//! - "Waffen Verbrauch", 120 usage rows: several rows per date and place; three weapons that
//!   are not in the items; a remark that the count is not exact.
//! - "Abrechnung": a settlement sheet (never imported).
//!
//! `inventar-beispiel.csv`: the items of the workbook as Excel in Switzerland saves "CSV":
//! Windows-1252, `;`, CRLF, dates `dd.mm.yyyy`, prices with `'`.
//!
//! `munition-pro-marke.csv`: the boxes of the workbook in the same CSV form, numbered per brand
//! and calibre as the old file does, every row with its number and none twice within a
//! product: it imports with every number unchanged.
//!
//! `munition-doppelte-nummer.csv`: five boxes of two products of one brand and calibre, one
//! number twice within a product (and once in the other product, which is no duplicate), one
//! box without a number.

use rust_xlsxwriter::{ExcelDateTime, Format, Formula, Workbook, Worksheet};

/// File names in `testdata/import/`.
pub const WORKBOOK: &str = "kalibri-beispiel.xlsx";
pub const ITEMS_CSV: &str = "inventar-beispiel.csv";
pub const BOXES_CSV: &str = "munition-pro-marke.csv";
pub const DUPLICATE_CSV: &str = "munition-doppelte-nummer.csv";

/// A small, fixed pseudo-random sequence (the files must not change between runs).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let index = usize::try_from(self.below(u64::try_from(items.len()).unwrap())).unwrap();
        &items[index]
    }

    /// A day from 2012 to 2025.
    fn day(&mut self) -> (u16, u8, u8) {
        let year = 2012 + u16::try_from(self.below(14)).unwrap();
        let month = 1 + u8::try_from(self.below(12)).unwrap();
        let day = 1 + u8::try_from(self.below(28)).unwrap();
        (year, month, day)
    }
}

/// An item row: Art, Unterklasse, Hersteller, Modell, Kaliber, Seriennummer, Beschreibung,
/// Kaufdatum, Preis (Rappen), Kaufort, Link.
pub struct ItemRow {
    pub art: &'static str,
    pub unterklasse: &'static str,
    pub hersteller: &'static str,
    pub modell: String,
    pub kaliber: &'static str,
    pub serial: String,
    pub beschreibung: &'static str,
    pub date: Option<(u16, u8, u8)>,
    pub price: Option<i64>,
    pub kaufort: &'static str,
    pub link: String,
}

pub const ITEM_HEADERS: [&str; 11] = [
    "Art",
    "Unterklasse",
    "Hersteller",
    "Modell",
    "Kaliber",
    "Seriennummer",
    "Beschreibung",
    "Kaufdatum",
    "Preis",
    "Kaufort",
    "Link",
];

#[allow(clippy::too_many_arguments)]
fn item(
    art: &'static str,
    unterklasse: &'static str,
    hersteller: &'static str,
    modell: &str,
    kaliber: &'static str,
    serial: &str,
    beschreibung: &'static str,
    date: Option<(u16, u8, u8)>,
    price: Option<i64>,
    kaufort: &'static str,
    link: &str,
) -> ItemRow {
    ItemRow {
        art,
        unterklasse,
        hersteller,
        modell: modell.to_owned(),
        kaliber,
        serial: serial.to_owned(),
        beschreibung,
        date,
        price,
        kaufort,
        link: link.to_owned(),
    }
}

/// The 40 items.
#[must_use]
#[allow(clippy::too_many_lines)] // the rows with their oddities, one by one
pub fn items() -> Vec<ItemRow> {
    let shop = "Musterwaffen AG";
    let other_shop = "Waffen Muster GmbH";
    let club = "Schützenverein Beispiel";
    let mut rows = vec![
        item(
            "Schusswaffe",
            "Pistole",
            "Muster Arms",
            "P 10",
            "9mm Para",
            "DEMO-0001",
            "mit 3x Magazin",
            Some((2019, 4, 12)),
            Some(89_000),
            shop,
            "https://musterwaffen.example/p10",
        ),
        item(
            "Schusswaffe",
            "Pistole",
            "MUSTER ARMS",
            "P 10 Compact",
            "9mm Luger",
            "DEMO-0002",
            "",
            Some((2021, 6, 3)),
            Some(92_000),
            shop,
            "",
        ),
        item(
            "Schusswaffe",
            "Gewehr",
            "Beispiel Werke",
            "Repetierer 308",
            ".308 Win",
            "DEMO-0003",
            "mit Zielfernrohr 3-9x40",
            Some((2018, 9, 30)),
            Some(185_000),
            other_shop,
            "https://waffen-muster.example/r308",
        ),
        item(
            "Schusswaffe",
            "Schalldämpfer",
            "Beispiel Werke",
            "SD 30",
            ".308 Win",
            "DEMO-0004",
            "Gewinde M15x1, passt auf Repetierer 308",
            Some((2020, 1, 15)),
            Some(64_000),
            other_shop,
            "",
        ),
        item(
            "Schusswaffe",
            "Armbrust",
            "Demo Bows",
            "Recurve 175",
            "",
            "DEMO-0000",
            "",
            Some((2016, 5, 20)),
            Some(42_000),
            shop,
            "",
        ),
        item(
            "Schusswaffe",
            "Armbrustpistole",
            "Demo Bows",
            "Mini 80",
            "",
            "DEMO-0000",
            "",
            Some((2016, 5, 20)),
            Some(8_990),
            shop,
            "",
        ),
        item(
            "Schusswaffe",
            "Flinte",
            "Beispiel Werke",
            "Bockflinte 12",
            "12/76",
            "DEMO-0005",
            "mit Lederetui",
            Some((2017, 11, 2)),
            Some(149_000),
            other_shop,
            "https://waffen-muster.example/bf12",
        ),
        item(
            "Schusswaffe",
            "Revolver",
            "Muster Arms",
            "R 6",
            ".357 Magnum",
            "DEMO-0006",
            "",
            Some((2031, 5, 1)),
            Some(110_000),
            shop,
            "",
        ),
        item(
            "Schusswaffe",
            "Pistole",
            "Demo Defense",
            "Sport 22",
            ".22 LR",
            "",
            "=Geschenk von Person 1",
            Some((2015, 8, 8)),
            None,
            club,
            "",
        ),
        item(
            "Schusswaffe",
            "Gewehr",
            "Demo Defense",
            "Kleinkaliber 22",
            ".22 LR",
            "DEMO-0007",
            "+ Riemen und Koffer",
            Some((2014, 3, 9)),
            Some(68_050),
            club,
            "",
        ),
        item(
            "Schusswaffe",
            "Gewehr",
            "Beispiel Werke",
            "Jagd 65",
            "6.5x55 SE",
            "DEMO-0008",
            "",
            Some((2022, 10, 1)),
            Some(212_000),
            other_shop,
            "https://waffen-muster.example/j65",
        ),
        item(
            "Schusswaffe",
            "Pistole",
            "Muster Arms",
            "P 12",
            "9mm Luger",
            "DEMO-0000",
            "",
            None,
            None,
            "",
            "",
        ),
    ];
    let knives = [
        ("Fixed Blade", "Klinge Demo", "Jagdmesser"),
        ("Taschenmesser", "Klinge Demo", "Offizier"),
        ("Fixed Blade", "Nordmesser Beispiel", "Bushcraft"),
        ("Taschenmesser", "Nordmesser Beispiel", "Klapp"),
    ];
    let tools = [
        ("Multitool", "Werkzeug Muster", "Multi"),
        ("Multitool", "Demo Tools", "Zange"),
    ];
    let mut dice = Dice(20_261_229);
    for n in 0..16_u32 {
        let (unterklasse, hersteller, base) = *dice.pick(&knives);
        let described = ["", "mit Lederetui", "Geschenk", ""];
        rows.push(item(
            "Messer",
            unterklasse,
            hersteller,
            &format!("{base} {}", 10 + n),
            "",
            "",
            described[usize::try_from(n).unwrap() % described.len()],
            Some(dice.day()),
            (n % 5 != 0).then(|| i64::try_from(2_000 + dice.below(30_000)).unwrap() / 10 * 10),
            if n % 3 == 0 { other_shop } else { shop },
            if n % 4 == 0 {
                "https://musterwaffen.example/messer"
            } else {
                ""
            },
        ));
    }
    for n in 0..6_u32 {
        let (unterklasse, hersteller, base) = *dice.pick(&tools);
        rows.push(item(
            "Werkzeug",
            unterklasse,
            hersteller,
            &format!("{base} {}", 100 + n),
            "",
            "",
            "",
            Some(dice.day()),
            Some(i64::try_from(5_000 + dice.below(15_000)).unwrap()),
            shop,
            "",
        ));
    }
    let firearms = [
        ("Pistole", "Muster Arms", "P", "9mm Luger"),
        ("Gewehr", "Beispiel Werke", "Repetierer", ".308 Win"),
        ("Pistole", "Demo Defense", "Sport", ".22 LR"),
        ("Revolver", "Muster Arms", "R", ".357 Magnum"),
    ];
    for n in 0..6_u32 {
        let (unterklasse, hersteller, base, kaliber) = *dice.pick(&firearms);
        rows.push(item(
            "Schusswaffe",
            unterklasse,
            hersteller,
            &format!("{base} {}", 20 + n),
            kaliber,
            &format!("DEMO-{:04}", 10 + n),
            if n == 2 { "3x Magazin" } else { "" },
            Some(dice.day()),
            Some(i64::try_from(60_000 + dice.below(150_000)).unwrap() / 100 * 100),
            if n % 2 == 0 { shop } else { other_shop },
            "",
        ));
    }
    assert_eq!(rows.len(), 40);
    rows
}

/// A box row of "Amunation".
pub struct BoxRow {
    pub art: &'static str,
    pub kaliber: &'static str,
    pub marke: &'static str,
    pub beschreibung: &'static str,
    pub number: Option<u32>,
    pub rounds: u32,
    pub used: u32,
    /// Rappen of the box; `None`: empty; the price "-" and the price per piece alone are
    /// marked below.
    pub total: Option<i64>,
    pub total_dash: bool,
    pub per_piece_only: Option<&'static str>,
    pub date: (u16, u8, u8),
    pub kaufort: &'static str,
    pub article: &'static str,
    pub remark: &'static str,
}

/// The products: Art, Kaliber, Marke, Beschreibung, box size, price of a box (Rappen),
/// article number. Products of one brand and calibre share their numbering.
const LOADS: &[(&str, &str, &str, &str, u32, i64, &str)] = &[
    (
        "Pistolenpatrone",
        "9mm Luger",
        "Muster Munition",
        "FMJ 124gr",
        50,
        2_450,
        "MM-9-124",
    ),
    (
        "Pistolenpatrone",
        "9mm Luger",
        "Muster Munition",
        "JHP 115gr",
        50,
        3_290,
        "MM-9-115",
    ),
    (
        "Pistolenpatrone",
        "9mm Para/Luger",
        "Beispiel Ammo",
        "FMJ 115gr",
        50,
        2_190,
        "",
    ),
    (
        "Gewehrpatrone",
        ".308 Win",
        "Muster Munition",
        "Match 168gr",
        20,
        3_980,
        "MM-308-168",
    ),
    (
        "Gewehrpatrone",
        ".308 Win",
        "Muster Munition",
        "FMJ 147gr",
        20,
        2_750,
        "MM-308-147",
    ),
    (
        "Kleinkaliber",
        ".22 LR",
        "Demo Cartridges",
        "Standard 40gr",
        50,
        690,
        "",
    ),
    (
        "Schrotpatrone",
        "12/70",
        "Beispiel Ammo",
        "Schrot 32g",
        25,
        1_150,
        "",
    ),
    (
        "Schrotpatrone",
        "12/70",
        "Beispiel Ammo",
        "Trap 24g",
        10,
        590,
        "",
    ),
    (
        "Pistolenpatrone",
        ".357 Magnum",
        "Beispiel Ammo",
        "JSP 158gr",
        50,
        4_200,
        "",
    ),
    (
        "Gewehrpatrone",
        "6.5x55 SE",
        "Demo Cartridges",
        "Jagd 140gr",
        20,
        5_400,
        "",
    ),
    (
        "Gewehrpatrone",
        "6.5x55 SE",
        "Demo Cartridges",
        "Match 123gr",
        20,
        4_800,
        "",
    ),
    (
        "Gewehrpatrone",
        "7.5x55",
        "Demo Cartridges",
        "GP 11 FMJ",
        20,
        4_200,
        "",
    ),
];

/// Which file the boxes are for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Boxes {
    /// The workbook: every oddity.
    Workbook,
    /// `munition-pro-marke.csv`: every row numbered, no number twice within a product.
    PerBrand,
}

/// The rows of "Amunation" (`Boxes::Workbook`), or of the CSV numbered per brand and calibre.
#[must_use]
pub fn boxes(which: Boxes) -> Vec<BoxRow> {
    let mut dice = Dice(4_711);
    let shops = [
        "Musterwaffen AG",
        "Waffen Muster GmbH",
        "Schützenverein Beispiel",
    ];
    let mut next_number: Vec<(&str, &str, u32)> = Vec::new();
    let mut rows = Vec::new();
    // Purchases of 1 to 6 equal boxes, until 266 boxes; then the crossbow bolts.
    while rows.len() < 266 {
        let (art, kaliber, marke, beschreibung, rounds, price, article) = *dice.pick(LOADS);
        let count = 1 + u32::try_from(dice.below(6)).unwrap();
        let date = dice.day();
        let kaufort = *dice.pick(&shops);
        // Box sizes other than the usual one now and then.
        let rounds = match dice.below(12) {
            0 => 25,
            1 => 10,
            2 if rounds == 50 => 5,
            _ => rounds,
        };
        for _ in 0..count {
            if rows.len() >= 266 {
                break;
            }
            let group = next_number
                .iter_mut()
                .find(|(m, k, _)| *m == marke && name_group(k) == name_group(kaliber));
            let number = if let Some((_, _, n)) = group {
                *n += 1;
                *n
            } else {
                next_number.push((marke, kaliber, 1));
                1
            };
            let used = match dice.below(4) {
                0 => rounds,
                1 => u32::try_from(dice.below(u64::from(rounds))).unwrap(),
                _ => 0,
            };
            rows.push(BoxRow {
                art,
                kaliber,
                marke,
                beschreibung,
                number: Some(number),
                rounds,
                used,
                total: Some(price * i64::from(rounds) / 50),
                total_dash: false,
                per_piece_only: None,
                date,
                kaufort,
                article,
                remark: "",
            });
        }
    }
    // Oddities on fixed rows.
    rows[17].total = None;
    rows[17].total_dash = true;
    rows[42].total = None;
    rows[42].per_piece_only = Some("0.45");
    rows[42].remark = "Preis aus Abrechnung";
    if which == Boxes::Workbook {
        for n in [60, 61, 62] {
            rows[n].number = None;
        }
        // A number twice within one product: the box after row 100 of the same product.
        let (marke, beschreibung) = (rows[100].marke, rows[100].beschreibung);
        let twin = (101..rows.len())
            .find(|n| rows[*n].marke == marke && rows[*n].beschreibung == beschreibung)
            .expect("a second box of the product");
        rows[twin].number = rows[100].number;
        rows[twin].remark = "Nummer doppelt vergeben";
    }
    // One description spelled another way: one product all the same.
    let spelled = (200..rows.len())
        .find(|n| rows[*n].beschreibung == "FMJ 124gr")
        .expect("a box of FMJ 124gr");
    rows[spelled].beschreibung = "FMJ 124 GR";
    rows[150].kaufort = "Schützenverein Beispiel";
    rows[150].remark = "am Stand gekauft";
    for n in 0..4_u32 {
        rows.push(BoxRow {
            art: "Armbrustbolzen",
            kaliber: "20 Zoll",
            marke: "Demo Bows",
            beschreibung: "Carbon Bolzen",
            number: Some(1 + n),
            rounds: if n < 2 { 3 } else { 2 },
            used: if n == 0 { 2 } else { 0 },
            total: Some(3_600),
            total_dash: false,
            per_piece_only: None,
            date: (2016, 5, 20),
            kaufort: "Musterwaffen AG",
            article: "",
            remark: if n == 0 { "2 von 3 gebraucht" } else { "" },
        });
    }
    assert_eq!(rows.len(), 270);
    rows
}

/// The five boxes of `munition-doppelte-nummer.csv`: rows 2 to 6 of the file; #2 twice in
/// "FMJ 124gr" (rows 3 and 5), #3 in "JHP 115gr" (no duplicate: another product), row 6
/// without a number.
#[must_use]
pub fn duplicate_boxes() -> Vec<BoxRow> {
    let fmj = |number: Option<u32>, used: u32, total: i64, date, kaufort, remark| BoxRow {
        art: "Pistolenpatrone",
        kaliber: "9mm Luger",
        marke: "Muster Munition",
        beschreibung: "FMJ 124gr",
        number,
        rounds: 50,
        used,
        total: Some(total),
        total_dash: false,
        per_piece_only: None,
        date,
        kaufort,
        article: "MM-9-124",
        remark,
    };
    let shop = "Musterwaffen AG";
    let other = "Waffen Muster GmbH";
    vec![
        fmj(Some(1), 50, 2_450, (2020, 3, 12), shop, ""),
        fmj(Some(2), 0, 2_450, (2020, 3, 12), shop, ""),
        BoxRow {
            beschreibung: "JHP 115gr",
            number: Some(3),
            article: "MM-9-115",
            ..fmj(Some(3), 0, 3_290, (2020, 3, 12), shop, "")
        },
        fmj(
            Some(2),
            10,
            2_500,
            (2021, 9, 4),
            other,
            "Nummer doppelt vergeben",
        ),
        fmj(None, 0, 2_500, (2021, 9, 4), other, ""),
    ]
}

/// "9mm Luger" and "9mm Para/Luger" are one calibre to the old numbering.
fn name_group(kaliber: &str) -> &str {
    if kaliber.starts_with("9mm") {
        "9mm"
    } else {
        kaliber
    }
}

pub const BOX_HEADERS: [&str; 15] = [
    "Art",
    "Kaliber",
    "Marke",
    "Beschreibung",
    "InvNr",
    "Stück",
    "Verschleiss",
    "Noch verfügbar",
    "Preis Total",
    "Preis pro Stück",
    "Kaufdatum",
    "Kaufort",
    "Art. Nr.",
    "Link",
    "Bemerkung",
];

const USAGE_HEADERS: [&str; 11] = [
    "Datum",
    "Hersteller",
    "Modell",
    "Seriennummer",
    "Grösse",
    "Marke",
    "Beschreibung",
    "Verbrauch",
    "Ort",
    "Anlage",
    "Bemerkung",
];

/// Rappen as francs with two decimals (`24.50`), from whole numbers only.
fn francs(rappen: i64) -> String {
    format!("{}.{:02}", rappen / 100, rappen % 100)
}

/// Rappen as the number a spreadsheet cell holds (read from the text: nothing is calculated
/// with floating point).
fn number(rappen: i64) -> f64 {
    francs(rappen).parse().unwrap()
}

/// Rappen per piece in francs to the thousandth, as a spreadsheet program shows it rounded.
fn per_piece(rappen: i64, rounds: u32) -> String {
    let thousandths = (rappen * 10 + i64::from(rounds) / 2) / i64::from(rounds);
    format!("{}.{:03}", thousandths / 1000, thousandths % 1000)
}

fn write_date(sheet: &mut Worksheet, row: u32, column: u16, day: (u16, u8, u8), format: &Format) {
    let date = ExcelDateTime::from_ymd(day.0, day.1, day.2).unwrap();
    sheet
        .write_datetime_with_format(row, column, &date, format)
        .unwrap();
}

fn write_text(sheet: &mut Worksheet, row: u32, column: u16, text: &str) {
    if !text.is_empty() {
        sheet.write_string(row, column, text).unwrap();
    }
}

/// The workbook.
#[must_use]
#[allow(clippy::too_many_lines)] // the sheets in the order of the file
pub fn workbook() -> Vec<u8> {
    let mut book = Workbook::new();
    // Fixed document properties: the file does not change with the time it is made.
    let created = ExcelDateTime::from_ymd(2026, 12, 29).unwrap();
    book.set_properties(
        &rust_xlsxwriter::DocProperties::new()
            .set_author("Kalibri")
            .set_creation_datetime(&created),
    );
    let date = Format::new().set_num_format("dd.mm.yyyy");
    let money = Format::new().set_num_format("0.00");
    let bold = Format::new().set_bold();

    let sheet = book.add_worksheet().set_name("Weapons & Tools").unwrap();
    sheet
        .write_string_with_format(0, 0, "Waffen und Werkzeuge (Beispieldaten)", &bold)
        .unwrap();
    for (column, header) in (0..).zip(ITEM_HEADERS) {
        sheet
            .write_string_with_format(2, column, header, &bold)
            .unwrap();
    }
    for (row, item) in (3..).zip(items()) {
        write_text(sheet, row, 0, item.art);
        write_text(sheet, row, 1, item.unterklasse);
        write_text(sheet, row, 2, item.hersteller);
        write_text(sheet, row, 3, &item.modell);
        write_text(sheet, row, 4, item.kaliber);
        write_text(sheet, row, 5, &item.serial);
        write_text(sheet, row, 6, item.beschreibung);
        if let Some(day) = item.date {
            write_date(sheet, row, 7, day, &date);
        }
        if let Some(price) = item.price {
            sheet
                .write_number_with_format(row, 8, number(price), &money)
                .unwrap();
        }
        write_text(sheet, row, 9, item.kaufort);
        write_text(sheet, row, 10, &item.link);
    }

    let sheet = book.add_worksheet().set_name("Amunation").unwrap();
    for (column, header) in (0..).zip(BOX_HEADERS) {
        sheet
            .write_string_with_format(0, column, header, &bold)
            .unwrap();
    }
    for (row, item) in (1..).zip(boxes(Boxes::Workbook)) {
        let line = row + 1;
        write_text(sheet, row, 0, item.art);
        write_text(sheet, row, 1, item.kaliber);
        write_text(sheet, row, 2, item.marke);
        write_text(sheet, row, 3, item.beschreibung);
        if let Some(number) = item.number {
            sheet.write_number(row, 4, number).unwrap();
        }
        sheet.write_number(row, 5, item.rounds).unwrap();
        sheet.write_number(row, 6, item.used).unwrap();
        sheet
            .write_formula(
                row,
                7,
                Formula::new(format!("=F{line}-G{line}"))
                    .set_result((item.rounds - item.used).to_string()),
            )
            .unwrap();
        if item.total_dash {
            sheet.write_string(row, 8, "-").unwrap();
        } else if let Some(total) = item.total {
            sheet
                .write_number_with_format(row, 8, number(total), &money)
                .unwrap();
            sheet
                .write_formula(
                    row,
                    9,
                    Formula::new(format!("=I{line}/F{line}"))
                        .set_result(per_piece(total, item.rounds)),
                )
                .unwrap();
        }
        if let Some(price) = item.per_piece_only {
            sheet.write_string(row, 9, price).unwrap();
        }
        write_date(sheet, row, 10, item.date, &date);
        write_text(sheet, row, 11, item.kaufort);
        write_text(sheet, row, 12, item.article);
        write_text(sheet, row, 14, item.remark);
    }

    let sheet = book.add_worksheet().set_name("Waffen Verbrauch").unwrap();
    for (column, header) in (0..).zip(USAGE_HEADERS) {
        sheet
            .write_string_with_format(0, column, header, &bold)
            .unwrap();
    }
    let all_items = items();
    let weapons: Vec<&ItemRow> = all_items.iter().filter(|i| !i.kaliber.is_empty()).collect();
    let foreign = [
        ("Demo Defense", "Leihpistole Verein", "", "9mm Luger"),
        ("Beispiel Werke", "Stgw Demo", "", "7.5x55 Swiss"),
        ("Muster Arms", "Flinte des Kollegen", "", "12/70"),
    ];
    let places = [
        ("Schiessanlage Beispiel", "25m"),
        ("Schiessanlage Beispiel", "50m"),
        ("Stand Musterdorf", "300m"),
        ("Stand Musterdorf", "Trap"),
    ];
    let mut dice = Dice(1_291);
    let mut row = 1;
    while row <= 120 {
        let day = dice.day();
        let (ort, anlage) = *dice.pick(&places);
        let lines = 1 + u32::try_from(dice.below(3)).unwrap();
        for _ in 0..lines {
            if row > 120 {
                break;
            }
            write_date(sheet, row, 0, day, &date);
            let (hersteller, modell, serial, kaliber) = if row % 17 == 0 {
                *dice.pick(&foreign)
            } else {
                let weapon = *dice.pick(&weapons);
                (
                    weapon.hersteller,
                    weapon.modell.as_str(),
                    weapon.serial.as_str(),
                    weapon.kaliber,
                )
            };
            write_text(sheet, row, 1, hersteller);
            write_text(sheet, row, 2, modell);
            write_text(sheet, row, 3, serial);
            write_text(sheet, row, 4, kaliber);
            let load = LOADS
                .iter()
                .find(|load| name_group(load.1) == name_group(kaliber))
                .copied();
            if let Some((_, _, marke, beschreibung, ..)) = load {
                write_text(sheet, row, 5, marke);
                write_text(sheet, row, 6, beschreibung);
            } else {
                write_text(sheet, row, 6, "Fremdmunition");
            }
            sheet
                .write_number(row, 7, u32::try_from(5 + dice.below(60)).unwrap())
                .unwrap();
            write_text(sheet, row, 8, ort);
            write_text(sheet, row, 9, anlage);
            if row == 33 {
                write_text(
                    sheet,
                    row,
                    10,
                    "ca., Person 2 hat etwa 6 Schuss in der eigenen Flinte verwendet",
                );
            }
            row += 1;
        }
    }

    let sheet = book.add_worksheet().set_name("Abrechnung").unwrap();
    for (column, header) in (0..).zip([
        "Position",
        "Person 1",
        "Person 2",
        "Person 3",
        "Person 4",
        "Total",
        "Checksumme",
    ]) {
        sheet
            .write_string_with_format(0, column, header, &bold)
            .unwrap();
    }
    for (row, (name, shares)) in (1..).zip([
        ("Munition 9mm", [20, 15, 10, 0]),
        ("Standmiete", [60, 60, 60, 0]),
    ]) {
        sheet.write_string(row, 0, name).unwrap();
        for (column, share) in (1..).zip(shares) {
            sheet.write_number(row, column, share).unwrap();
        }
        let line = row + 1;
        let total: i32 = shares.iter().sum();
        sheet
            .write_formula(
                row,
                5,
                Formula::new(format!("=SUM(B{line}:E{line})")).set_result(total.to_string()),
            )
            .unwrap();
        sheet
            .write_formula(
                row,
                6,
                Formula::new(format!("=F{line}-SUM(B{line}:E{line})")).set_result("0"),
            )
            .unwrap();
    }
    book.save_to_buffer().unwrap()
}

/// The items as CSV the way Excel in Switzerland saves it.
#[must_use]
pub fn items_csv() -> Vec<u8> {
    let mut text = ITEM_HEADERS.join(";");
    text.push_str("\r\n");
    for item in items() {
        let date = item
            .date
            .map_or_default(|(y, m, d)| format!("{d:02}.{m:02}.{y}"));
        let price = item.price.map_or_default(|rappen| {
            let francs = rappen / 100;
            let whole = if francs >= 1000 {
                format!("{}'{:03}", francs / 1000, francs % 1000)
            } else {
                francs.to_string()
            };
            format!("{whole}.{:02}", rappen % 100)
        });
        let fields = [
            item.art.to_owned(),
            item.unterklasse.to_owned(),
            item.hersteller.to_owned(),
            item.modell.clone(),
            item.kaliber.to_owned(),
            item.serial.clone(),
            item.beschreibung.to_owned(),
            date,
            price,
            item.kaufort.to_owned(),
            item.link.clone(),
        ];
        let quoted: Vec<String> = fields
            .iter()
            .map(|field| {
                if field.contains([';', '"', '\n']) {
                    format!("\"{}\"", field.replace('"', "\"\""))
                } else {
                    field.clone()
                }
            })
            .collect();
        text.push_str(&quoted.join(";"));
        text.push_str("\r\n");
    }
    let (bytes, _, unmappable) = encoding_rs::WINDOWS_1252.encode(&text);
    assert!(!unmappable, "every character fits Windows-1252");
    bytes.into_owned()
}

/// Boxes as CSV the way Excel in Switzerland saves "Amunation": the formulas as their values.
#[must_use]
pub fn boxes_csv(rows: &[BoxRow]) -> Vec<u8> {
    let mut text = BOX_HEADERS.join(";");
    text.push_str("\r\n");
    for row in rows {
        let (total, per_round) = if row.total_dash {
            ("-".to_owned(), String::new())
        } else if let Some(total) = row.total {
            (francs(total), per_piece(total, row.rounds))
        } else {
            (String::new(), row.per_piece_only.unwrap_or("").to_owned())
        };
        let (y, m, d) = row.date;
        let fields = [
            row.art.to_owned(),
            row.kaliber.to_owned(),
            row.marke.to_owned(),
            row.beschreibung.to_owned(),
            row.number.map_or_default(|n| n.to_string()),
            row.rounds.to_string(),
            row.used.to_string(),
            (row.rounds - row.used).to_string(),
            total,
            per_round,
            format!("{d:02}.{m:02}.{y}"),
            row.kaufort.to_owned(),
            row.article.to_owned(),
            String::new(),
            row.remark.to_owned(),
        ];
        text.push_str(&fields.join(";"));
        text.push_str("\r\n");
    }
    let (bytes, _, unmappable) = encoding_rs::WINDOWS_1252.encode(&text);
    assert!(!unmappable, "every character fits Windows-1252");
    bytes.into_owned()
}

/// Every fixture: file name and content.
#[must_use]
pub fn all() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (WORKBOOK, workbook()),
        (ITEMS_CSV, items_csv()),
        (BOXES_CSV, boxes_csv(&boxes(Boxes::PerBrand))),
        (DUPLICATE_CSV, boxes_csv(&duplicate_boxes())),
    ]
}
