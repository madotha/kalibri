-- M1.12 import of the ammunition sheet (concept/flows.md 6, data-model.md 4 and 8). Forward only.
-- A released migration is never edited.
--
-- The rows an import of boxes creates carry `import_batch_id` like those of M1.11, so undo
-- deletes exactly them: products, purchases, boxes, their `opening` movements, and the
-- spellings the import recorded as aliases of a calibre. The box numbers stay as M1.8 holds
-- them: a number is recorded by the trigger when its box is written and goes only with its
-- product, so undo of a batch takes the numbers of the products it created along, and leaves
-- the numbers it gave in a product that was there before given (never given again).

ALTER TABLE import_rows DROP CONSTRAINT import_rows_sheet_kind_check,
    ADD CONSTRAINT import_rows_sheet_kind_check CHECK (sheet_kind IN ('items', 'ammo'));

ALTER TABLE calibre_aliases ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE ammo_types ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE purchases ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE ammo_boxes ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE ammo_movements ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);

CREATE INDEX calibre_aliases_import_batch_idx ON calibre_aliases (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX ammo_types_import_batch_idx ON ammo_types (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX purchases_import_batch_idx ON purchases (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX ammo_boxes_import_batch_idx ON ammo_boxes (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX ammo_movements_import_batch_idx ON ammo_movements (import_batch_id) WHERE import_batch_id IS NOT NULL;
