-- M1.11 import engine: batches, the rows they wrote, and the fingerprints of the file rows they
-- imported (concept/data-model.md 9, flows.md 6). Forward only. A released migration is never
-- edited.
--
-- A batch is one committed import (one file, one transaction). Every row it creates carries
-- `import_batch_id`, so undo deletes exactly those rows; the batch itself stays, marked
-- `undone_at`. The file is never stored: only its name, its type and counts (`summary`).
--
-- `import_rows` remembers which rows of a file a batch imported, as a keyed hash of the row's
-- cells (HMAC under the data key's index key, never the cells): a later file with the same row
-- shows it as "schon importiert". Two equal rows of one file are told apart by `occurrence`
-- (1, 2, …), so a file with three equal rows after a batch with two of them brings one new.
-- An undone batch takes its fingerprints along.
--
-- References are (…, inventory_id) foreign keys like every domain table: a batch, its rows and
-- what it created always belong to one inventory.

CREATE TABLE import_batches (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    file_name    text        NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 255),
    file_type    text        NOT NULL CHECK (file_type IN ('xlsx', 'csv')),
    -- Per sheet: its kind and the counts of new, skipped and excluded rows; per table: how many
    -- rows the batch created (undo compares them with what is left).
    summary      jsonb       NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    undone_at    timestamptz,
    UNIQUE (id, inventory_id)
);
CREATE INDEX import_batches_inventory_idx ON import_batches (inventory_id, created_at);

CREATE TABLE import_rows (
    inventory_id uuid    NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    batch_id     uuid    NOT NULL,
    sheet_kind   text    NOT NULL CHECK (sheet_kind IN ('items')),
    fingerprint  bytea   NOT NULL CHECK (octet_length(fingerprint) = 32),
    occurrence   integer NOT NULL CHECK (occurrence >= 1),
    PRIMARY KEY (inventory_id, sheet_kind, fingerprint, occurrence),
    FOREIGN KEY (batch_id, inventory_id) REFERENCES import_batches (id, inventory_id)
        ON DELETE CASCADE
);
CREATE INDEX import_rows_batch_idx ON import_rows (batch_id);

-- The rows a batch created. No delete action: batches are never deleted, only undone (and
-- removed with their inventory, together with these rows).
ALTER TABLE categories ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE subcategories ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE manufacturers ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE vendors ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE calibres ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);
ALTER TABLE items ADD COLUMN import_batch_id uuid,
    ADD FOREIGN KEY (import_batch_id, inventory_id) REFERENCES import_batches (id, inventory_id);

CREATE INDEX categories_import_batch_idx ON categories (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX subcategories_import_batch_idx ON subcategories (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX manufacturers_import_batch_idx ON manufacturers (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX vendors_import_batch_idx ON vendors (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX calibres_import_batch_idx ON calibres (import_batch_id) WHERE import_batch_id IS NOT NULL;
CREATE INDEX items_import_batch_idx ON items (import_batch_id) WHERE import_batch_id IS NOT NULL;
