/**
 * The key two spellings of a name share: lower case, letters and digits only ("GLOCK" = "Glock", "9 x 19" = "9×19").
 * The server's rule for unique names (`backend/crates/kalibri/src/lists/mod.rs`); both run `testdata/name-keys.json`.
 */
export const nameKey = (name: string): string =>
	name
		.replaceAll('×', 'x')
		.toLowerCase()
		.replace(/[^\p{Alphabetic}\p{N}]/gu, '');
