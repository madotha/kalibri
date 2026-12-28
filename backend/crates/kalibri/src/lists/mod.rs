//! Rules of the lists (categories, manufacturers, vendors, calibres) that need no database:
//! the name key and the starting values.

pub mod seeds;

/// The key two spellings of a name share: lower case, letters and digits only ("GLOCK" =
/// "Glock", "9 x 19" = "9×19"). Empty for a name without letters or digits, which is
/// refused. The browser has the same function (`frontend/src/lib/lists/name-key.ts`); both
/// run `testdata/name-keys.json`.
#[must_use]
pub fn name_key(name: &str) -> String {
    name.chars()
        .map(|c| if c == '×' { 'x' } else { c })
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_keys_follow_the_shared_vectors() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../testdata/name-keys.json"
        ))
        .expect("testdata/name-keys.json");
        let vectors: Vec<(String, String)> = serde_json::from_str(&text).unwrap();
        assert!(vectors.len() > 5, "too few vectors");
        for (name, key) in vectors {
            assert_eq!(name_key(&name), key, "{name:?}");
        }
    }
}
