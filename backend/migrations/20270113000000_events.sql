-- M3.2 events (Anlässe) and their settlement (concept/data-model.md 6 and 7.3). Forward only. A
-- released migration is never edited.
--
-- - An event names its place and a facility of that place like a session; a merge of places
--   moves them (ON UPDATE CASCADE of (facility_id, place_id)).
-- - Its participants are names typed per event, unique within it by their key; the user is the
--   one row with `is_self` (no name: the page shows "Ich"), made with the event.
-- - A session of an event (`range_sessions.event_id`) is a normal session: it books stock and
--   counts for the weapons. Each of its lines names a participant of the event
--   (`session_lines.participant_id`), the app keeps them in the same event. A participant that
--   lines name cannot be deleted (no delete action).
-- - `event_prep_rates`: one row per weapon of the inventory that has a line with shots in the
--   event; the app keeps them in step with the sessions.
-- - `cost_lines` and `cost_shares` (with `event_id` in both keys, so a share is of a line and a
--   participant of the same event); `event_box_prices`: a price typed for one event.
-- - Final: `snapshot` holds the settlement as calculated when the event was finalised, so later
--   changes of prices, boxes or lists do not change it; reopening discards it. Only a draft can
--   go to the trash. Deleting an event for good takes the sessions along that are still in the
--   trash with it (a live session keeps its event out of the trash; its movements would refuse
--   the delete).

CREATE TABLE events (
    id                uuid        PRIMARY KEY DEFAULT uuidv7(),
    inventory_id      uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    name              text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    date              date        NOT NULL,
    place_id          uuid,
    facility_id       uuid,
    note              text        CHECK (char_length(note) BETWEEN 1 AND 2000),
    status            text        NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'final')),
    -- "Mich einbeziehen": whether the user's shots count when the preparation is split.
    prep_include_self boolean     NOT NULL DEFAULT true,
    finalised_at      timestamptz,
    snapshot          jsonb,
    -- Made in the browser with the draft: a second save of the same form is a no-op.
    client_id         uuid,
    deleted_at        timestamptz,
    version           integer     NOT NULL DEFAULT 1,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CHECK ((status = 'final') = (finalised_at IS NOT NULL)),
    CHECK ((status = 'final') = (snapshot IS NOT NULL)),
    CHECK (status = 'draft' OR deleted_at IS NULL),
    CHECK (facility_id IS NULL OR place_id IS NOT NULL),
    FOREIGN KEY (place_id, inventory_id) REFERENCES places (id, inventory_id),
    FOREIGN KEY (facility_id, place_id) REFERENCES facilities (id, place_id) ON UPDATE CASCADE,
    UNIQUE (inventory_id, client_id),
    UNIQUE (id, inventory_id)
);
CREATE INDEX events_inventory_idx ON events (inventory_id, date);
CREATE INDEX events_place_idx ON events (place_id) WHERE place_id IS NOT NULL;
CREATE INDEX events_facility_idx ON events (facility_id) WHERE facility_id IS NOT NULL;

CREATE TABLE event_participants (
    id           uuid    PRIMARY KEY DEFAULT uuidv7(),
    inventory_id uuid    NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    event_id     uuid    NOT NULL,
    -- Null for the user.
    name         text    CHECK (char_length(name) BETWEEN 1 AND 50),
    name_key     text    CHECK (char_length(name_key) >= 1),
    is_self      boolean NOT NULL DEFAULT false,
    -- "bezahlt": when the money arrived.
    paid_on      date,
    sort         integer NOT NULL CHECK (sort >= 0),
    CHECK (is_self = (name IS NULL)),
    CHECK ((name IS NULL) = (name_key IS NULL)),
    CHECK (NOT is_self OR paid_on IS NULL),
    FOREIGN KEY (event_id, inventory_id) REFERENCES events (id, inventory_id) ON DELETE CASCADE,
    -- Two participants may swap their names in one save.
    CONSTRAINT event_participants_name_key UNIQUE (event_id, name_key) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE (id, inventory_id),
    UNIQUE (id, event_id)
);
CREATE UNIQUE INDEX event_participants_self_idx ON event_participants (event_id) WHERE is_self;
CREATE INDEX event_participants_names_idx ON event_participants (inventory_id, name_key)
    WHERE name_key IS NOT NULL;

ALTER TABLE range_sessions ADD COLUMN event_id uuid,
    ADD FOREIGN KEY (event_id, inventory_id) REFERENCES events (id, inventory_id) ON DELETE CASCADE;
CREATE INDEX range_sessions_event_idx ON range_sessions (event_id) WHERE event_id IS NOT NULL;

ALTER TABLE session_lines
    ADD COLUMN participant_id      uuid,
    -- The price of foreign ammunition for a settlement (the line's participant pays it).
    ADD COLUMN foreign_price_rappen bigint CHECK (foreign_price_rappen BETWEEN 0 AND 9007199254740991),
    ADD CONSTRAINT session_lines_foreign_price_needs_foreign
        CHECK (foreign_price_rappen IS NULL OR foreign_ammo IS NOT NULL),
    -- Checked at commit: deleting an event takes its participants and its sessions (those in
    -- the trash) in one cascade whose order is not the database's concern. A participant with
    -- lines is refused by the app before (409 participant_in_use), and by this key at commit.
    ADD FOREIGN KEY (participant_id, inventory_id) REFERENCES event_participants (id, inventory_id)
        DEFERRABLE INITIALLY DEFERRED;
CREATE INDEX session_lines_participant_idx ON session_lines (participant_id)
    WHERE participant_id IS NOT NULL;

CREATE TABLE event_prep_rates (
    inventory_id uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    event_id     uuid        NOT NULL,
    item_id      uuid        NOT NULL,
    rate_rappen  bigint      NOT NULL CHECK (rate_rappen BETWEEN 0 AND 9007199254740991),
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (event_id, item_id),
    FOREIGN KEY (event_id, inventory_id) REFERENCES events (id, inventory_id) ON DELETE CASCADE,
    FOREIGN KEY (item_id, inventory_id) REFERENCES items (id, inventory_id) ON DELETE CASCADE
);
CREATE INDEX event_prep_rates_item_idx ON event_prep_rates (item_id);

CREATE TABLE cost_lines (
    id                uuid          PRIMARY KEY DEFAULT uuidv7(),
    inventory_id      uuid          NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    event_id          uuid          NOT NULL,
    section           text          NOT NULL CHECK (section IN ('service', 'other')),
    description       text          NOT NULL CHECK (char_length(description) BETWEEN 1 AND 200),
    quantity          numeric(9, 3) NOT NULL DEFAULT 0 CHECK (quantity >= 0),
    unit_price_rappen bigint        NOT NULL DEFAULT 0
        CHECK (unit_price_rappen BETWEEN 0 AND 9007199254740991),
    -- round(quantity × unit price); for `direct` the sum of the typed amounts (calc).
    total_rappen      bigint        NOT NULL CHECK (total_rappen BETWEEN 0 AND 9007199254740991),
    split             text          NOT NULL DEFAULT 'by_shots'
        CHECK (split IN ('by_shots', 'equal', 'direct')),
    sort              integer       NOT NULL CHECK (sort >= 0),
    FOREIGN KEY (event_id, inventory_id) REFERENCES events (id, inventory_id) ON DELETE CASCADE,
    UNIQUE (id, inventory_id),
    UNIQUE (id, event_id)
);
CREATE INDEX cost_lines_event_idx ON cost_lines (event_id, sort);

CREATE TABLE cost_shares (
    inventory_id   uuid    NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    event_id       uuid    NOT NULL,
    line_id        uuid    NOT NULL,
    participant_id uuid    NOT NULL,
    -- `equal`: ticked; `direct`: the typed amount.
    included       boolean NOT NULL DEFAULT false,
    amount_rappen  bigint  CHECK (amount_rappen BETWEEN 0 AND 9007199254740991),
    PRIMARY KEY (line_id, participant_id),
    FOREIGN KEY (line_id, event_id) REFERENCES cost_lines (id, event_id) ON DELETE CASCADE,
    FOREIGN KEY (participant_id, event_id) REFERENCES event_participants (id, event_id)
        ON DELETE CASCADE,
    FOREIGN KEY (event_id, inventory_id) REFERENCES events (id, inventory_id) ON DELETE CASCADE
);
CREATE INDEX cost_shares_participant_idx ON cost_shares (participant_id);

CREATE TABLE event_box_prices (
    inventory_id uuid   NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    event_id     uuid   NOT NULL,
    box_id       uuid   NOT NULL,
    price_rappen bigint NOT NULL CHECK (price_rappen BETWEEN 0 AND 9007199254740991),
    PRIMARY KEY (event_id, box_id),
    FOREIGN KEY (event_id, inventory_id) REFERENCES events (id, inventory_id) ON DELETE CASCADE,
    FOREIGN KEY (box_id, inventory_id) REFERENCES ammo_boxes (id, inventory_id) ON DELETE CASCADE
);
CREATE INDEX event_box_prices_box_idx ON event_box_prices (box_id);

CREATE TRIGGER events_updated_at BEFORE UPDATE ON events
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
