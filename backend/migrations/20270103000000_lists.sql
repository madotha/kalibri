-- M1.3 lists: the values the user extends (concept/data-model.md 2): categories and
-- subcategories, manufacturers, vendors, calibres with aliases and accepted calibres.
-- Forward only. A released migration is never edited.
--
-- Deleting: an inventory takes its lists along (ON DELETE CASCADE on inventory_id). They are
-- part of it; the guard against losing an inventory by accident is RESTRICT on its owner
-- (M1.2). Links between lists are ON DELETE NO ACTION (checked at the end of the statement,
-- so the cascade of a whole inventory passes): a row in use cannot be deleted. Later tables
-- (items, M1.5) reference (id, inventory_id) in the same way.

-- The starting values are written at the first use of the lists, in the owner's language
-- then (the wizard has chosen it by then; also for inventories from before this update).
ALTER TABLE inventories ADD COLUMN lists_seeded_at timestamptz;

CREATE TABLE categories (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    scope        text        NOT NULL CHECK (scope IN ('item', 'ammo')),
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    -- Lower case, letters and digits only: "Fixed Blade" and "fixed-blade" are one.
    name_key     text        NOT NULL CHECK (name_key <> ''),
    -- What the app does with items of this category.
    kind         text        CHECK (kind IN ('shooting', 'blade', 'tool', 'accessory', 'other')),
    reusable     boolean,
    sort         integer     NOT NULL,
    hidden       boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((scope = 'item') = (kind IS NOT NULL)),
    CHECK ((scope = 'ammo') = (reusable IS NOT NULL)),
    UNIQUE (inventory_id, scope, name_key),
    UNIQUE (id, inventory_id)
);

CREATE TABLE subcategories (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    category_id  uuid        NOT NULL,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key     text        NOT NULL CHECK (name_key <> ''),
    sort         integer     NOT NULL,
    hidden       boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    -- Of the same inventory, whatever the code does.
    FOREIGN KEY (category_id, inventory_id) REFERENCES categories (id, inventory_id),
    UNIQUE (category_id, name_key),
    UNIQUE (id, inventory_id)
);
CREATE INDEX subcategories_inventory_idx ON subcategories (inventory_id);

CREATE TABLE manufacturers (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key     text        NOT NULL CHECK (name_key <> ''),
    hidden       boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (inventory_id, name_key),
    UNIQUE (id, inventory_id)
);

CREATE TABLE vendors (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key     text        NOT NULL CHECK (name_key <> ''),
    kind         text        NOT NULL CHECK (kind IN ('shop', 'club', 'person', 'other')),
    url          text        CHECK (char_length(url) BETWEEN 1 AND 500),
    note         text        CHECK (char_length(note) BETWEEN 1 AND 500),
    hidden       boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (inventory_id, name_key),
    UNIQUE (id, inventory_id)
);

CREATE TABLE calibres (
    id               uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id     uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    name             text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key         text        NOT NULL CHECK (name_key <> ''),
    low_stock_rounds integer     CHECK (low_stock_rounds BETWEEN 1 AND 1000000),
    note             text        CHECK (char_length(note) BETWEEN 1 AND 500),
    hidden           boolean     NOT NULL DEFAULT false,
    version          integer     NOT NULL DEFAULT 1,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (inventory_id, name_key),
    UNIQUE (id, inventory_id)
);

-- Other spellings of a calibre; part of it and deleted with it. Names and aliases share one
-- set of keys per inventory; the app checks that across the two tables.
CREATE TABLE calibre_aliases (
    id           uuid PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    calibre_id   uuid NOT NULL,
    alias        text NOT NULL CHECK (char_length(alias) BETWEEN 1 AND 100),
    alias_key    text NOT NULL CHECK (alias_key <> ''),
    FOREIGN KEY (calibre_id, inventory_id) REFERENCES calibres (id, inventory_id) ON DELETE CASCADE,
    UNIQUE (inventory_id, alias_key)
);
CREATE INDEX calibre_aliases_calibre_idx ON calibre_aliases (calibre_id);

-- A chamber also takes these calibres. The chamber's list is part of it; a calibre that
-- another one accepts is in use.
CREATE TABLE calibre_accepts (
    inventory_id       uuid NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    chamber_calibre_id uuid NOT NULL,
    ammo_calibre_id    uuid NOT NULL,
    PRIMARY KEY (chamber_calibre_id, ammo_calibre_id),
    CHECK (chamber_calibre_id <> ammo_calibre_id),
    FOREIGN KEY (chamber_calibre_id, inventory_id) REFERENCES calibres (id, inventory_id) ON DELETE CASCADE,
    FOREIGN KEY (ammo_calibre_id, inventory_id) REFERENCES calibres (id, inventory_id)
);
CREATE INDEX calibre_accepts_ammo_idx ON calibre_accepts (ammo_calibre_id);
CREATE INDEX calibre_accepts_inventory_idx ON calibre_accepts (inventory_id);

CREATE TRIGGER categories_updated_at BEFORE UPDATE ON categories
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER subcategories_updated_at BEFORE UPDATE ON subcategories
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER manufacturers_updated_at BEFORE UPDATE ON manufacturers
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER vendors_updated_at BEFORE UPDATE ON vendors
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER calibres_updated_at BEFORE UPDATE ON calibres
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
