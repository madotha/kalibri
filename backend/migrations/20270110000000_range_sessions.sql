-- M2.2 shooting sessions (Schiessen): a session with its lines, the boxes a user chose for a
-- line, and the ledger's `session` movements (concept/data-model.md 5). Forward only. A
-- released migration is never edited.
--
-- - A session refers to its place and to a facility of that place; when a merge of places
--   moves a facility, the session follows (ON UPDATE CASCADE of (facility_id, place_id)).
-- - A line refers to an item, a product and a calibre of the same inventory without a delete
--   action: what a line names is in use (an item is not deleted for good, a product or
--   calibre only merged). A line goes with its session.
-- - The booking of a line is its `session` movements (one per box, linked by
--   `session_line_id`); the app removes them before their line, so the link has no delete
--   action. Saving a session again replaces them in one statement (`db::ammo::book_all`),
--   so the box's bounds hold for the result, not for a half-way state.
-- - The boxes a user chose for a line (`session_line_boxes`) are kept apart from what was
--   booked: they are booked again when the session comes back from the trash. A box deleted
--   for good takes its choice along.

ALTER TABLE facilities ADD CONSTRAINT facilities_id_place_key UNIQUE (id, place_id);

CREATE TABLE range_sessions (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    date         date        NOT NULL,
    place_id     uuid,
    facility_id  uuid,
    note         text        CHECK (char_length(note) BETWEEN 1 AND 2000),
    -- Made in the browser with the draft: a second save of the same draft is a no-op.
    client_id    uuid,
    deleted_at   timestamptz,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (facility_id IS NULL OR place_id IS NOT NULL),
    FOREIGN KEY (place_id, inventory_id) REFERENCES places (id, inventory_id),
    FOREIGN KEY (facility_id, place_id) REFERENCES facilities (id, place_id) ON UPDATE CASCADE,
    UNIQUE (inventory_id, client_id),
    UNIQUE (id, inventory_id)
);
CREATE INDEX range_sessions_inventory_idx ON range_sessions (inventory_id, date);
CREATE INDEX range_sessions_place_idx ON range_sessions (place_id) WHERE place_id IS NOT NULL;
CREATE INDEX range_sessions_facility_idx ON range_sessions (facility_id) WHERE facility_id IS NOT NULL;

CREATE TABLE session_lines (
    id                 uuid        PRIMARY KEY DEFAULT uuidv7(),
    -- Directly of the inventory too: an inventory that goes takes the lines along in the same
    -- step as the lists they name.
    inventory_id       uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    session_id         uuid        NOT NULL,
    sort               integer     NOT NULL CHECK (sort >= 0),
    -- A weapon of the inventory (own or borrowed), or a one-off foreign one as text, or
    -- neither (rounds handed to someone).
    item_id            uuid,
    foreign_weapon     text        CHECK (char_length(foreign_weapon) BETWEEN 1 AND 100),
    -- Ammunition from the stock, or foreign ammunition as text with an optional calibre.
    ammo_type_id       uuid,
    foreign_ammo       text        CHECK (char_length(foreign_ammo) BETWEEN 1 AND 200),
    foreign_calibre_id uuid,
    shots              integer     NOT NULL CHECK (shots BETWEEN 0 AND 1000000),
    -- Rounds that leave the stock; `consumed = -sum(movements) + unallocated` while the
    -- session is not in the trash (the app keeps it; a test checks it).
    consumed           integer     NOT NULL CHECK (consumed BETWEEN 0 AND 1000000),
    approximate        boolean     NOT NULL DEFAULT false,
    books_stock        boolean     NOT NULL,
    unallocated        integer     NOT NULL DEFAULT 0,
    note               text        CHECK (char_length(note) BETWEEN 1 AND 1000),
    created_at         timestamptz NOT NULL DEFAULT now(),
    CHECK (item_id IS NULL OR foreign_weapon IS NULL),
    CHECK ((ammo_type_id IS NULL) <> (foreign_ammo IS NULL)),
    CHECK (foreign_calibre_id IS NULL OR foreign_ammo IS NOT NULL),
    CHECK (NOT books_stock OR ammo_type_id IS NOT NULL),
    CHECK (unallocated BETWEEN 0 AND consumed),
    CHECK (books_stock OR unallocated = 0),
    FOREIGN KEY (session_id, inventory_id) REFERENCES range_sessions (id, inventory_id)
        ON DELETE CASCADE,
    FOREIGN KEY (item_id, inventory_id) REFERENCES items (id, inventory_id),
    FOREIGN KEY (ammo_type_id, inventory_id) REFERENCES ammo_types (id, inventory_id),
    FOREIGN KEY (foreign_calibre_id, inventory_id) REFERENCES calibres (id, inventory_id),
    UNIQUE (id, inventory_id)
);
CREATE INDEX session_lines_session_idx ON session_lines (session_id, sort);
CREATE INDEX session_lines_item_idx ON session_lines (item_id) WHERE item_id IS NOT NULL;
CREATE INDEX session_lines_ammo_type_idx ON session_lines (ammo_type_id) WHERE ammo_type_id IS NOT NULL;
CREATE INDEX session_lines_calibre_idx ON session_lines (foreign_calibre_id)
    WHERE foreign_calibre_id IS NOT NULL;

-- The boxes the user chose for a line ("Schachteln wählen"), with the rounds from each.
CREATE TABLE session_line_boxes (
    inventory_id    uuid    NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    session_line_id uuid    NOT NULL,
    box_id          uuid    NOT NULL,
    sort            integer NOT NULL CHECK (sort >= 0),
    rounds          integer NOT NULL CHECK (rounds BETWEEN 1 AND 1000000),
    PRIMARY KEY (session_line_id, box_id),
    FOREIGN KEY (session_line_id, inventory_id) REFERENCES session_lines (id, inventory_id)
        ON DELETE CASCADE,
    FOREIGN KEY (box_id, inventory_id) REFERENCES ammo_boxes (id, inventory_id) ON DELETE CASCADE
);
CREATE INDEX session_line_boxes_box_idx ON session_line_boxes (box_id);

ALTER TABLE ammo_movements DROP CONSTRAINT ammo_movements_reason_check,
    ADD CONSTRAINT ammo_movements_reason_check
        CHECK (reason IN ('opening', 'adjustment', 'given', 'defective', 'lost', 'session')),
    ADD COLUMN session_line_id uuid,
    ADD CONSTRAINT ammo_movements_session_line_check
        CHECK ((reason = 'session') = (session_line_id IS NOT NULL)),
    ADD FOREIGN KEY (session_line_id, inventory_id) REFERENCES session_lines (id, inventory_id);
CREATE INDEX ammo_movements_session_line_idx ON ammo_movements (session_line_id)
    WHERE session_line_id IS NOT NULL;

CREATE TRIGGER range_sessions_updated_at BEFORE UPDATE ON range_sessions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
