-- M2.7 import of the usage sheet ("Schiessdaten", concept/flows.md 6, data-model.md 5 and 9).
-- Forward only. A released migration is never edited.
--
-- - The sessions an import creates carry `import_batch_id` like the rows of M1.11 and M1.12, so
--   undo deletes exactly them; their lines go with them (ON DELETE CASCADE). The places and
--   facilities the import creates for Ort and Anlage carry it too.
-- - `range_sessions.history`: a session of the past, imported from the usage sheet. Its lines
--   never book stock (`books_stock = false`, no movements): the ammunition sheet holds the
--   rounds used per box already. It stays so when the session is edited later.
-- - `items.to_complete` ("zu ergänzen"): a weapon the import created from a usage row, with
--   only what that row says. It is cleared when the item is saved once.

ALTER TABLE import_rows DROP CONSTRAINT import_rows_sheet_kind_check,
    ADD CONSTRAINT import_rows_sheet_kind_check
        CHECK (sheet_kind IN ('items', 'ammo', 'sessions'));

ALTER TABLE range_sessions ADD COLUMN history boolean NOT NULL DEFAULT false,
    ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE places ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE facilities ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);

ALTER TABLE items ADD COLUMN to_complete boolean NOT NULL DEFAULT false;

CREATE INDEX range_sessions_import_batch_idx ON range_sessions (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX places_import_batch_idx ON places (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX facilities_import_batch_idx ON facilities (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX items_to_complete_idx ON items (inventory_id) WHERE to_complete;
