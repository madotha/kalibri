//! The calibre a spelling of the file probably means, when its name key matches no calibre
//! and no alias (`concept/flows.md` 6, step 4; R-22). Proposed as an alias of that calibre;
//! the user confirms or declines (then it is created as a calibre of its own).
//!
//! Two rules, each only when it points to exactly one calibre:
//!
//! 1. Two spellings in one: "9mm Para/Luger" stands for "9mm Para" and "9mm Luger" (the word
//!    after the slash replaces the last word before it); the parts that are a calibre or an
//!    alias must all be the same calibre.
//! 2. More or fewer words: the words of the spelling begin with all words of a calibre's name
//!    or alias ("12/70 Trap", ".308 Win Match"), or the words of a name or alias begin with
//!    all words of the spelling ("7.5x55" for "7.5x55 Swiss", ".357" for ".357 Magnum"). Words
//!    are compared by their name key, so ".308" and "308" are one word.
//!
//! "9mm" alone matches "9mm Luger" and "9mm Kurz" (an alias of ".380 ACP"): two calibres, no
//! proposal.

use std::collections::HashSet;

use uuid::Uuid;

use crate::lists::name_key;

/// The words of a spelling, each as its name key; words without letters or digits are left
/// out.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(name_key)
        .filter(|word| !word.is_empty())
        .collect()
}

/// The calibre (its ID) that `spelling` probably means, among `known`: every name and alias
/// with the ID of its calibre.
#[must_use]
pub fn calibre<'a>(
    spelling: &str,
    known: impl IntoIterator<Item = (&'a str, Uuid)>,
) -> Option<Uuid> {
    let known: Vec<(String, Vec<String>, Uuid)> = known
        .into_iter()
        .map(|(name, id)| (name_key(name), words(name), id))
        .collect();
    let by_key = |key: &str| {
        known
            .iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, _, id)| *id)
    };
    // 1. Two spellings in one.
    if let Some((before, after)) = spelling.split_once('/') {
        let after = after.trim();
        if !after.is_empty() && !after.contains(char::is_whitespace) && !after.contains('/') {
            let mut first: Vec<&str> = before.split_whitespace().collect();
            if first.len() >= 2 {
                let whole = first.join(" ");
                first.pop();
                first.push(after);
                let other = first.join(" ");
                let found: HashSet<Uuid> = [whole, other]
                    .iter()
                    .filter_map(|part| by_key(&name_key(part)))
                    .collect();
                if found.len() == 1 {
                    return found.into_iter().next();
                }
            }
        }
    }
    // 2. More or fewer words.
    let spelled = words(spelling);
    if spelled.is_empty() {
        return None;
    }
    let found: HashSet<Uuid> = known
        .iter()
        .filter(|(_, name, _)| {
            !name.is_empty() && (spelled.starts_with(name) || name.starts_with(&spelled))
        })
        .map(|(_, _, id)| *id)
        .collect();
    if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::seeds::CALIBRES;

    /// The starting calibres, each with an ID made from its position.
    fn seeded() -> Vec<(&'static str, Uuid)> {
        CALIBRES
            .iter()
            .zip(1_u128..)
            .flat_map(|(calibre, n)| {
                std::iter::once(calibre.name)
                    .chain(calibre.aliases.iter().copied())
                    .map(move |name| (name, Uuid::from_u128(n)))
            })
            .collect()
    }

    fn proposed(spelling: &str) -> Option<&'static str> {
        let id = calibre(spelling, seeded())?;
        CALIBRES
            .iter()
            .zip(1_u128..)
            .find(|(_, n)| Uuid::from_u128(*n) == id)
            .map(|(c, _)| c.name)
    }

    #[test]
    fn similar_spellings_are_proposed_as_aliases() {
        for (spelling, calibre) in [
            ("9mm Luger/Para", "9mm Luger"),
            ("9 mm Parabellum/Luger", "9mm Luger"),
            ("7.5x55", "7.5x55 Swiss"),
            ("12/70 Trap", "12/70"),
            (".308 Win Match", ".308 Winchester"),
            (".357", ".357 Magnum"),
            (".22 lr Standard", ".22 LR"),
        ] {
            assert_eq!(proposed(spelling), Some(calibre), "{spelling}");
        }
    }

    #[test]
    fn nothing_is_proposed_when_none_or_two_calibres_fit() {
        for spelling in [
            "6.5 Creedmoor",
            "9mm",
            ".44",
            "12",
            "5.56/7.62 NATO",
            ".308 Win/7.62 NATO",
            "20 Zoll",
            ".22 WMR",
            "",
            "-",
        ] {
            assert_eq!(proposed(spelling), None, "{spelling}");
        }
    }
}
