-- M1.7 mounts: which accessory is assigned to which weapon, from when to when
-- (concept/data-model.md 3). Forward only. A released migration is never edited.
--
-- The app holds the kinds (an accessory on a shooting item) under the inventory's lock; the
-- database holds that both are items of the inventory, that an accessory has at most one open
-- assignment and that no assignment ends before it starts. A mount is part of both its items:
-- it goes with either when that one is deleted for good (from the trash), and with the
-- inventory. An item in the trash keeps its mounts, so restoring it brings them back.

CREATE TABLE mounts (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    inventory_id         uuid        NOT NULL REFERENCES inventories (id) ON DELETE CASCADE,
    accessory_item_id    uuid        NOT NULL,
    host_item_id         uuid        NOT NULL,
    mounted_on           date        NOT NULL,
    removed_on           date,
    note                 text        CHECK (char_length(note) BETWEEN 1 AND 200),
    -- The item whose disposal ended the assignment: undoing that disposal reopens it.
    ended_by_disposal_of uuid,
    created_at           timestamptz NOT NULL DEFAULT now(),
    CHECK (accessory_item_id <> host_item_id),
    CHECK (removed_on >= mounted_on),
    CHECK (ended_by_disposal_of IS NULL
           OR (removed_on IS NOT NULL
               AND ended_by_disposal_of IN (accessory_item_id, host_item_id))),
    FOREIGN KEY (accessory_item_id, inventory_id) REFERENCES items (id, inventory_id)
        ON DELETE CASCADE,
    FOREIGN KEY (host_item_id, inventory_id) REFERENCES items (id, inventory_id)
        ON DELETE CASCADE
);
CREATE UNIQUE INDEX mounts_open_key ON mounts (accessory_item_id) WHERE removed_on IS NULL;
CREATE INDEX mounts_accessory_idx ON mounts (accessory_item_id);
CREATE INDEX mounts_host_idx ON mounts (host_item_id);
CREATE INDEX mounts_inventory_idx ON mounts (inventory_id);
