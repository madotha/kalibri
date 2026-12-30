-- M2.1 places and facilities: where sessions happen (concept/data-model.md 2).
-- Forward only. A released migration is never edited.
--
-- Lists like those of M1.3: an inventory takes them along (ON DELETE CASCADE), and the
-- reference of a facility to its place is composite and without a delete action, so a
-- place with facilities is in use. Sessions (M2.2) and events (M3.2) reference
-- (id, inventory_id) in the same way.

CREATE TABLE places (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key     text        NOT NULL CHECK (name_key <> ''),
    note         text        CHECK (char_length(note) BETWEEN 1 AND 500),
    hidden       boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (inventory_id, name_key),
    UNIQUE (id, inventory_id)
);

CREATE TABLE facilities (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    place_id     uuid        NOT NULL,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key     text        NOT NULL CHECK (name_key <> ''),
    -- Rent per hour in whole Rappen (up to 2^53 - 1, exact in the browser).
    rate_rappen  bigint      CHECK (rate_rappen BETWEEN 0 AND 9007199254740991),
    note         text        CHECK (char_length(note) BETWEEN 1 AND 500),
    hidden       boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    -- Of the same inventory, whatever the code does.
    FOREIGN KEY (place_id, inventory_id) REFERENCES places (id, inventory_id),
    UNIQUE (place_id, name_key),
    UNIQUE (id, inventory_id)
);
CREATE INDEX facilities_inventory_idx ON facilities (inventory_id);

CREATE TRIGGER places_updated_at BEFORE UPDATE ON places
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER facilities_updated_at BEFORE UPDATE ON facilities
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
