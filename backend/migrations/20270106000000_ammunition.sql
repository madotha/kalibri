-- M1.8 ammunition: products, purchases, boxes and the ledger of their movements
-- (concept/data-model.md 4). Forward only. A released migration is never edited.
--
-- Two rules are held by the database itself, whatever path writes:
--
-- 1. The ledger. A box's `rounds_remaining` is `rounds_initial` plus the sum of its movements,
--    recomputed by one function (`ammo_box_from_ledger`) before every write of the box and
--    after every movement that is added or removed; a value written by hand is overwritten.
--    `CHECK (rounds_remaining BETWEEN 0 AND rounds_initial)` refuses a movement or a smaller
--    box that would leave fewer than none or more than the box holds. Movements are never
--    changed (a correction is a new movement), only removed with their box (or, from M2.2, by
--    saving their session again).
--
-- 2. Box numbers. Every number a product gives is recorded in `ammo_box_numbers` (a box refers
--    to its row), so a number is given once per product, also after its box was deleted for
--    good; the record is removed only with the product. `next_box_no` is always past every
--    number given and never goes down. Giving a number (a new box, a renumbered box, a box
--    that a merge moves) records it and moves `next_box_no` in the same statement.
--
-- References to the lists are (…_id, inventory_id) foreign keys without a delete action, as
-- for items: a list entry in use cannot be deleted, only merged or hidden.

CREATE TABLE ammo_types (
    id                   uuid         PRIMARY KEY DEFAULT uuidv7(),
    inventory_id         uuid         NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    category_id          uuid         NOT NULL,
    calibre_id           uuid         NOT NULL,
    manufacturer_id      uuid         NOT NULL,
    name                 text         NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key             text         NOT NULL CHECK (name_key <> ''),
    bullet_weight_gr     numeric(6,1) CHECK (bullet_weight_gr > 0),
    bullet_kind          text         CHECK (char_length(bullet_kind) BETWEEN 1 AND 50),
    -- The number the next box gets: past every number this product has given.
    next_box_no          integer      NOT NULL DEFAULT 1 CHECK (next_box_no BETWEEN 1 AND 1000000),
    -- Pre-fill the next purchase; a purchase updates them.
    default_rounds       integer      CHECK (default_rounds BETWEEN 1 AND 1000000),
    default_price_rappen bigint       CHECK (default_price_rappen BETWEEN 0 AND 9007199254740991),
    default_vendor_id    uuid,
    article_no           text         CHECK (char_length(article_no) BETWEEN 1 AND 100),
    url                  text         CHECK (char_length(url) BETWEEN 1 AND 500),
    reusable             boolean      NOT NULL DEFAULT false,
    hidden               boolean      NOT NULL DEFAULT false,
    version              integer      NOT NULL DEFAULT 1,
    created_at           timestamptz  NOT NULL DEFAULT now(),
    -- Set by the app with each change the user makes.
    updated_at           timestamptz  NOT NULL DEFAULT now(),
    FOREIGN KEY (category_id, inventory_id) REFERENCES categories (id, inventory_id),
    FOREIGN KEY (calibre_id, inventory_id) REFERENCES calibres (id, inventory_id),
    FOREIGN KEY (manufacturer_id, inventory_id) REFERENCES manufacturers (id, inventory_id),
    FOREIGN KEY (default_vendor_id, inventory_id) REFERENCES vendors (id, inventory_id),
    -- One product per brand, calibre and description.
    UNIQUE (inventory_id, manufacturer_id, calibre_id, name_key),
    UNIQUE (id, inventory_id)
);
CREATE INDEX ammo_types_category_idx ON ammo_types (category_id);
CREATE INDEX ammo_types_calibre_idx ON ammo_types (calibre_id);
CREATE INDEX ammo_types_manufacturer_idx ON ammo_types (manufacturer_id);
CREATE INDEX ammo_types_vendor_idx ON ammo_types (default_vendor_id) WHERE default_vendor_id IS NOT NULL;

-- Every number a product has given, kept after its box is gone: never given twice.
-- Of the inventory through the product only, so that the record goes with the product alone.
CREATE TABLE ammo_box_numbers (
    inventory_id uuid    NOT NULL,
    ammo_type_id uuid    NOT NULL,
    box_no       integer NOT NULL CHECK (box_no BETWEEN 1 AND 999999),
    PRIMARY KEY (ammo_type_id, box_no),
    FOREIGN KEY (ammo_type_id, inventory_id) REFERENCES ammo_types (id, inventory_id)
        ON DELETE CASCADE
);
CREATE INDEX ammo_box_numbers_inventory_idx ON ammo_box_numbers (inventory_id);

-- Boxes and items bought together. Always there for a box; optional for an item.
CREATE TABLE purchases (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id    uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    date            date        NOT NULL,
    vendor_id       uuid,
    -- Shown with the purchase, not spread over the boxes.
    shipping_rappen bigint      CHECK (shipping_rappen BETWEEN 0 AND 9007199254740991),
    note            text        CHECK (char_length(note) BETWEEN 1 AND 1000),
    version         integer     NOT NULL DEFAULT 1,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (vendor_id, inventory_id) REFERENCES vendors (id, inventory_id),
    UNIQUE (id, inventory_id)
);
CREATE INDEX purchases_inventory_idx ON purchases (inventory_id, date);
CREATE INDEX purchases_vendor_idx ON purchases (vendor_id) WHERE vendor_id IS NOT NULL;

ALTER TABLE items ADD COLUMN purchase_id uuid;
ALTER TABLE items ADD FOREIGN KEY (purchase_id, inventory_id) REFERENCES purchases (id, inventory_id);
CREATE INDEX items_purchase_idx ON items (purchase_id) WHERE purchase_id IS NOT NULL;

CREATE TABLE ammo_boxes (
    id               uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id     uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    ammo_type_id     uuid        NOT NULL,
    box_no           integer     NOT NULL CHECK (box_no BETWEEN 1 AND 999999),
    purchase_id      uuid        NOT NULL,
    rounds_initial   integer     NOT NULL CHECK (rounds_initial BETWEEN 1 AND 1000000),
    -- Kept by `ammo_box_from_ledger`: rounds_initial + sum(movements.rounds).
    rounds_remaining integer     NOT NULL,
    -- Empty: unknown (R-24).
    price_rappen     bigint      CHECK (price_rappen BETWEEN 0 AND 9007199254740991),
    lot_no           text        CHECK (char_length(lot_no) BETWEEN 1 AND 100),
    article_no       text        CHECK (char_length(article_no) BETWEEN 1 AND 100),
    url              text        CHECK (char_length(url) BETWEEN 1 AND 500),
    note             text        CHECK (char_length(note) BETWEEN 1 AND 1000),
    -- Kept with rounds_remaining: the first movement's date while something is used, the
    -- last one's while the box is empty.
    opened_on        date,
    emptied_on       date,
    deleted_at       timestamptz,
    version          integer     NOT NULL DEFAULT 1,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT ammo_boxes_remaining_in_box CHECK (rounds_remaining BETWEEN 0 AND rounds_initial),
    CHECK ((opened_on IS NULL) = (rounds_remaining = rounds_initial)),
    CHECK ((emptied_on IS NULL) = (rounds_remaining > 0)),
    FOREIGN KEY (ammo_type_id, inventory_id) REFERENCES ammo_types (id, inventory_id),
    FOREIGN KEY (ammo_type_id, box_no) REFERENCES ammo_box_numbers (ammo_type_id, box_no),
    FOREIGN KEY (purchase_id, inventory_id) REFERENCES purchases (id, inventory_id),
    CONSTRAINT ammo_boxes_number_key UNIQUE (ammo_type_id, box_no),
    UNIQUE (id, inventory_id)
);
CREATE INDEX ammo_boxes_inventory_idx ON ammo_boxes (inventory_id);
CREATE INDEX ammo_boxes_purchase_idx ON ammo_boxes (purchase_id);
CREATE INDEX ammo_boxes_deleted_idx ON ammo_boxes (inventory_id, deleted_at) WHERE deleted_at IS NOT NULL;

-- The ledger. Signed: negative takes rounds out, positive puts them back (only a stock count
-- does). `session` (with its session line) comes with sessions in M2.2.
-- Of the inventory through the box only: a box is always deleted before its movements, so
-- removing them never recomputes a box half way (an inventory that goes takes its boxes).
CREATE TABLE ammo_movements (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL,
    box_id       uuid        NOT NULL,
    rounds       integer     NOT NULL CHECK (rounds <> 0 AND rounds BETWEEN -1000000 AND 1000000),
    reason       text        NOT NULL
                             CHECK (reason IN ('opening', 'adjustment', 'given', 'defective', 'lost')),
    date         date        NOT NULL,
    note         text        CHECK (char_length(note) BETWEEN 1 AND 500),
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (reason = 'adjustment' OR rounds < 0),
    -- Part of the box: deleted with it.
    FOREIGN KEY (box_id, inventory_id) REFERENCES ammo_boxes (id, inventory_id) ON DELETE CASCADE
);
CREATE INDEX ammo_movements_box_idx ON ammo_movements (box_id);
CREATE INDEX ammo_movements_inventory_idx ON ammo_movements (inventory_id);

-- The one place that computes a box's stock from its ledger (before every write of a box).
CREATE FUNCTION ammo_box_from_ledger() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    moved     bigint;
    first_day date;
    last_day  date;
BEGIN
    SELECT coalesce(sum(rounds), 0), min(date), max(date) INTO moved, first_day, last_day
    FROM ammo_movements WHERE box_id = NEW.id;
    NEW.rounds_remaining := NEW.rounds_initial + moved;
    NEW.opened_on := CASE WHEN NEW.rounds_remaining <> NEW.rounds_initial THEN first_day END;
    NEW.emptied_on := CASE WHEN NEW.rounds_remaining = 0 THEN last_day END;
    RETURN NEW;
END $$;
CREATE TRIGGER ammo_boxes_ledger BEFORE INSERT OR UPDATE ON ammo_boxes
    FOR EACH ROW EXECUTE FUNCTION ammo_box_from_ledger();

-- A movement added or removed recomputes its box (through the function above).
CREATE FUNCTION ammo_movement_booked() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE ammo_boxes SET rounds_remaining = rounds_remaining
    WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.box_id ELSE NEW.box_id END;
    RETURN NULL;
END $$;
CREATE TRIGGER ammo_movements_booked AFTER INSERT OR DELETE ON ammo_movements
    FOR EACH ROW EXECUTE FUNCTION ammo_movement_booked();

-- A movement is never changed: a correction is a new movement.
CREATE FUNCTION ammo_movement_unchanged() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'a movement is never changed; book a correction'
        USING ERRCODE = 'integrity_constraint_violation';
END $$;
CREATE TRIGGER ammo_movements_unchanged BEFORE UPDATE ON ammo_movements
    FOR EACH ROW EXECUTE FUNCTION ammo_movement_unchanged();

-- A box that gets a number (new, renumbered, or moved to another product by a merge) records
-- it for its product (refused if the product gave it before) and moves next_box_no past it.
CREATE FUNCTION ammo_box_number_given() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' OR NEW.box_no <> OLD.box_no OR NEW.ammo_type_id <> OLD.ammo_type_id THEN
        INSERT INTO ammo_box_numbers (inventory_id, ammo_type_id, box_no)
        VALUES (NEW.inventory_id, NEW.ammo_type_id, NEW.box_no);
        UPDATE ammo_types SET next_box_no = greatest(next_box_no, NEW.box_no + 1)
        WHERE id = NEW.ammo_type_id;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER ammo_boxes_number BEFORE INSERT OR UPDATE ON ammo_boxes
    FOR EACH ROW EXECUTE FUNCTION ammo_box_number_given();

-- next_box_no never goes down.
CREATE FUNCTION ammo_type_next_box_no_grows() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.next_box_no < OLD.next_box_no THEN
        RAISE EXCEPTION 'next_box_no never goes down' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER ammo_types_next_box_no BEFORE UPDATE ON ammo_types
    FOR EACH ROW EXECUTE FUNCTION ammo_type_next_box_no_grows();

-- A given number stays recorded while its product exists.
CREATE FUNCTION ammo_box_number_kept() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' OR EXISTS (SELECT 1 FROM ammo_types WHERE id = OLD.ammo_type_id) THEN
        RAISE EXCEPTION 'a given box number stays recorded'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER ammo_box_numbers_kept BEFORE UPDATE OR DELETE ON ammo_box_numbers
    FOR EACH ROW EXECUTE FUNCTION ammo_box_number_kept();
