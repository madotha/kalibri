//! Writes the invented import fixtures into the directory given: `scripts/make-import-fixtures`
//! (`testdata/import/`). The content is made by `tests/server/import_fixtures.rs`, which the
//! API tests also use to check that the committed files are current.

#[path = "../tests/server/import_fixtures.rs"]
mod import_fixtures;

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("usage: make_import_fixtures <directory>");
    for (name, bytes) in import_fixtures::all() {
        let path = std::path::Path::new(&dir).join(name);
        std::fs::write(&path, bytes).expect("the fixture is written");
        println!("{}", path.display());
    }
}
