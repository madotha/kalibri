-- M1.5 items: weapons, blades, tools and accessories of an inventory, with their calibres
-- (concept/data-model.md 3). Forward only. A released migration is never edited.
--
-- Class A (concept/security-and-privacy.md 1): the columns ending in `_enc` hold values the app
-- encrypted with the data key, bound to (table, column, row ID, inventory ID). The row ID is
-- therefore made by the app (UUIDv7) before the values are encrypted: `id` has no default.
-- `serial_bidx` is the keyed hash of the normalised serial number, for exact matches only.
--
-- References to the lists are (…_id, inventory_id) foreign keys without a delete action: a
-- list entry an item refers to (also one in the trash) cannot be deleted, only merged or
-- hidden. The subcategory belongs to the item's category: (subcategory_id, category_id)
-- refers to the subcategory with ON UPDATE CASCADE, so a subcategory that a merge of
-- categories moves takes its items along.

ALTER TABLE subcategories ADD CONSTRAINT subcategories_id_category_id_key UNIQUE (id, category_id);

CREATE TABLE items (
    id                    uuid        PRIMARY KEY,
    inventory_id          uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    category_id           uuid        NOT NULL,
    subcategory_id        uuid,
    manufacturer_id       uuid,
    model                 text        NOT NULL CHECK (char_length(model) BETWEEN 1 AND 100),
    description           text        CHECK (char_length(description) BETWEEN 1 AND 2000),
    label                 text        CHECK (char_length(label) BETWEEN 1 AND 30),
    quantity              integer     NOT NULL DEFAULT 1 CHECK (quantity BETWEEN 1 AND 1000000),
    serial_number_enc     bytea,
    serial_bidx           bytea       CHECK (octet_length(serial_bidx) = 32),
    ownership             text        NOT NULL DEFAULT 'own' CHECK (ownership IN ('own', 'borrowed')),
    lender_enc            bytea,
    -- Whole Rappen, 0 to 2^53 - 1 (the calc bounds).
    list_price_rappen     bigint      CHECK (list_price_rappen BETWEEN 0 AND 9007199254740991),
    paid_price_rappen     bigint      CHECK (paid_price_rappen BETWEEN 0 AND 9007199254740991),
    purchase_date         date,
    vendor_id             uuid,
    purchase_url          text        CHECK (char_length(purchase_url) BETWEEN 1 AND 500),
    article_no            text        CHECK (char_length(article_no) BETWEEN 1 AND 100),
    condition             text        CHECK (condition IN ('new', 'used')),
    notes_enc             bytea,
    round_count_start     integer     NOT NULL DEFAULT 0 CHECK (round_count_start >= 0),
    history_unknown       boolean     NOT NULL DEFAULT false,
    prep_rate_rappen      bigint      CHECK (prep_rate_rappen BETWEEN 0 AND 9007199254740991),
    status                text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disposed')),
    disposal_kind         text        CHECK (disposal_kind IN
                                          ('sold', 'given', 'returned', 'handed_in', 'destroyed', 'lost', 'stolen')),
    disposal_date         date,
    disposal_price_rappen bigint      CHECK (disposal_price_rappen BETWEEN 0 AND 9007199254740991),
    disposal_buyer_enc    bytea,
    disposal_note_enc     bytea,
    -- In the trash since then; gone for good 30 days later.
    deleted_at            timestamptz,
    version               integer     NOT NULL DEFAULT 1,
    created_at            timestamptz NOT NULL DEFAULT now(),
    -- Set by the app with each change the user makes; no trigger, so that `kalibri admin
    -- rotate-data-key` re-encrypts a row without making it look edited.
    updated_at            timestamptz NOT NULL DEFAULT now(),
    -- A lender only for a borrowed item.
    CHECK (ownership = 'borrowed' OR lender_enc IS NULL),
    -- No hash without a serial number (after a change of the data key, a value that did not
    -- open keeps no hash).
    CHECK (serial_number_enc IS NOT NULL OR serial_bidx IS NULL),
    -- The disposal record is there exactly when the item is disposed.
    CHECK ((status = 'disposed') = (disposal_kind IS NOT NULL)),
    CHECK ((disposal_kind IS NULL) = (disposal_date IS NULL)),
    CHECK (status = 'disposed' OR (disposal_price_rappen IS NULL AND disposal_buyer_enc IS NULL
                                   AND disposal_note_enc IS NULL)),
    -- Only a borrowed item goes back.
    CHECK (disposal_kind IS DISTINCT FROM 'returned' OR ownership = 'borrowed'),
    FOREIGN KEY (category_id, inventory_id) REFERENCES categories (id, inventory_id),
    FOREIGN KEY (subcategory_id, inventory_id) REFERENCES subcategories (id, inventory_id),
    FOREIGN KEY (subcategory_id, category_id) REFERENCES subcategories (id, category_id)
        ON UPDATE CASCADE,
    FOREIGN KEY (manufacturer_id, inventory_id) REFERENCES manufacturers (id, inventory_id),
    FOREIGN KEY (vendor_id, inventory_id) REFERENCES vendors (id, inventory_id),
    UNIQUE (id, inventory_id)
);
CREATE INDEX items_inventory_idx ON items (inventory_id);
CREATE INDEX items_serial_bidx_idx ON items (inventory_id, serial_bidx) WHERE serial_bidx IS NOT NULL;
-- The own short code is unique per inventory, in any case, also against items in the trash.
CREATE UNIQUE INDEX items_label_key ON items (inventory_id, lower(label)) WHERE label IS NOT NULL;
CREATE INDEX items_category_idx ON items (category_id);
CREATE INDEX items_subcategory_idx ON items (subcategory_id) WHERE subcategory_id IS NOT NULL;
CREATE INDEX items_manufacturer_idx ON items (manufacturer_id) WHERE manufacturer_id IS NOT NULL;
CREATE INDEX items_vendor_idx ON items (vendor_id) WHERE vendor_id IS NOT NULL;
CREATE INDEX items_deleted_idx ON items (inventory_id, deleted_at) WHERE deleted_at IS NOT NULL;

-- The calibres of an item (conversion kit, exchangeable barrel); one of them is the primary.
-- Part of the item: deleted with it.
CREATE TABLE item_calibres (
    inventory_id uuid    NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    item_id      uuid    NOT NULL,
    calibre_id   uuid    NOT NULL,
    is_primary   boolean NOT NULL DEFAULT false,
    PRIMARY KEY (item_id, calibre_id),
    FOREIGN KEY (item_id, inventory_id) REFERENCES items (id, inventory_id) ON DELETE CASCADE,
    FOREIGN KEY (calibre_id, inventory_id) REFERENCES calibres (id, inventory_id)
);
CREATE UNIQUE INDEX item_calibres_primary_key ON item_calibres (item_id) WHERE is_primary;
CREATE INDEX item_calibres_calibre_idx ON item_calibres (calibre_id);
CREATE INDEX item_calibres_inventory_idx ON item_calibres (inventory_id);
