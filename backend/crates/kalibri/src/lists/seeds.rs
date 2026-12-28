//! The starting values of a new inventory's lists, in German or English. Ordinary rows
//! afterwards: renamed, merged, hidden or deleted like any other. Manufacturers and vendors
//! start empty.

/// An item category: name (de, en), kind, subcategories (de, en).
pub struct ItemCategory {
    pub name: (&'static str, &'static str),
    pub kind: &'static str,
    pub subcategories: &'static [(&'static str, &'static str)],
}

/// An ammunition category: name (de, en) and whether its rounds are used again.
pub struct AmmoCategory {
    pub name: (&'static str, &'static str),
    pub reusable: bool,
}

/// A calibre: its name, other spellings and the calibres its chamber also takes (by name).
pub struct Calibre {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub accepts: &'static [&'static str],
}

pub const ITEM_CATEGORIES: &[ItemCategory] = &[
    ItemCategory {
        name: ("Schusswaffe", "Firearm"),
        kind: "shooting",
        subcategories: &[
            ("Pistole", "Pistol"),
            ("Revolver", "Revolver"),
            ("Gewehr", "Rifle"),
            ("Flinte", "Shotgun"),
            ("Armbrust", "Crossbow"),
            ("Armbrustpistole", "Pistol crossbow"),
        ],
    },
    ItemCategory {
        name: ("Messer", "Knife"),
        kind: "blade",
        subcategories: &[
            ("Fixed Blade", "Fixed blade"),
            ("Taschenmesser", "Pocket knife"),
            ("Schwert", "Sword"),
        ],
    },
    ItemCategory {
        name: ("Werkzeug", "Tool"),
        kind: "tool",
        subcategories: &[("Multitool", "Multitool")],
    },
    ItemCategory {
        name: ("Zubehör", "Accessory"),
        kind: "accessory",
        subcategories: &[
            ("Schalldämpfer", "Suppressor"),
            ("Zielfernrohr", "Rifle scope"),
            ("Rotpunkt", "Red dot"),
            ("Magazin", "Magazine"),
            ("Lampe", "Light"),
            ("Holster", "Holster"),
        ],
    },
    ItemCategory {
        name: ("Sonstiges", "Other"),
        kind: "other",
        subcategories: &[],
    },
];

const fn ammo(de: &'static str, en: &'static str, reusable: bool) -> AmmoCategory {
    AmmoCategory {
        name: (de, en),
        reusable,
    }
}

pub const AMMO_CATEGORIES: &[AmmoCategory] = &[
    ammo("Pistolenpatrone", "Pistol cartridge", false),
    ammo("Gewehrpatrone", "Rifle cartridge", false),
    ammo("Schrotpatrone", "Shotshell", false),
    ammo("Flintenlaufgeschoss", "Shotgun slug", false),
    ammo("Kleinkaliber", "Rimfire", false),
    ammo("Luftdruck", "Airgun pellet", false),
    ammo("Armbrustbolzen", "Crossbow bolt", true),
    ammo("Pfeil", "Arrow", true),
];

const fn calibre(
    name: &'static str,
    aliases: &'static [&'static str],
    accepts: &'static [&'static str],
) -> Calibre {
    Calibre {
        name,
        aliases,
        accepts,
    }
}

pub const CALIBRES: &[Calibre] = &[
    calibre(
        "9mm Luger",
        &[
            "9mm Para",
            "9mm Para/Luger",
            "9mm Parabellum",
            "9x19",
            "9x19mm",
        ],
        &[],
    ),
    calibre("7.65mm Para", &["7.65x21"], &[]),
    calibre(".380 ACP", &["9mm Kurz", "9x17"], &[]),
    calibre(".40 S&W", &[], &[]),
    calibre(".45 ACP", &[".45 Auto"], &[]),
    calibre(".38 Special", &[".38 Spl"], &[]),
    calibre(".357 Magnum", &[".357 Mag"], &[".38 Special"]),
    calibre(".44 Special", &[".44 Spl"], &[]),
    calibre(".44 Magnum", &[".44 Mag", ".44 Rem Mag"], &[".44 Special"]),
    calibre(".22 LR", &["22 Long Rifle"], &[]),
    calibre(".223 Remington", &[".223 Rem"], &[]),
    calibre("5.56x45mm", &["5.56 NATO"], &[".223 Remington"]),
    calibre(".308 Winchester", &[".308 Win"], &[]),
    calibre("7.62x51mm", &["7.62 NATO"], &[]),
    calibre("7.5x55 Swiss", &["GP11", "7.5x55mm"], &[]),
    calibre(".30-06 Springfield", &[".30-06"], &[]),
    calibre("12/67.5", &[], &[]),
    calibre("12/70", &[], &["12/67.5"]),
    calibre("12/76", &[], &["12/70", "12/67.5"]),
    calibre("20/70", &[], &[]),
    calibre("20/76", &[], &["20/70"]),
    calibre("4.5mm", &[".177", "4.5mm Diabolo"], &[]),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::lists::name_key;

    fn unique<'a>(names: impl IntoIterator<Item = &'a str>) {
        let mut seen = HashSet::new();
        for name in names {
            let key = name_key(name);
            assert!(!key.is_empty() && seen.insert(key), "{name:?}");
        }
    }

    #[test]
    fn the_starting_values_keep_the_unique_keys_in_both_languages() {
        unique(ITEM_CATEGORIES.iter().map(|c| c.name.0));
        unique(ITEM_CATEGORIES.iter().map(|c| c.name.1));
        unique(AMMO_CATEGORIES.iter().map(|c| c.name.0));
        unique(AMMO_CATEGORIES.iter().map(|c| c.name.1));
        for category in ITEM_CATEGORIES {
            unique(category.subcategories.iter().map(|s| s.0));
            unique(category.subcategories.iter().map(|s| s.1));
        }
        // Names and aliases share one set of keys.
        unique(
            CALIBRES
                .iter()
                .flat_map(|c| std::iter::once(&c.name).chain(c.aliases))
                .copied(),
        );
        for calibre in CALIBRES {
            for accepted in calibre.accepts {
                assert_ne!(*accepted, calibre.name);
                assert!(CALIBRES.iter().any(|c| c.name == *accepted), "{accepted}");
            }
        }
    }
}
