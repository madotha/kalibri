-- M1.2 inventories: one per user, the scope of every domain row (concept/data-model.md 2).
-- Forward only. A released migration is never edited.

-- Every domain row of later steps carries `inventory_id`, and every domain query filters by
-- the inventory of the signed-in session (concept/security-and-privacy.md 4.2).
CREATE TABLE inventories (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    -- Exactly one per user. RESTRICT: deleting an account never takes an inventory with it by
    -- accident; the deletion of an account deletes its inventory explicitly first, in the same
    -- transaction, after its confirmation with step-up (concept/data-model.md 9).
    owner_id    uuid        NOT NULL UNIQUE REFERENCES users (id) ON DELETE RESTRICT,
    name        text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    -- Low-stock thresholds and last used values of later steps.
    settings    jsonb       NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(settings) = 'object'),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER inventories_updated_at BEFORE UPDATE ON inventories
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Created with the account, in the same statement and so the same transaction, whichever path
-- makes it (first run, invitation, single sign-on, and any later one; also a previous release
-- running on this schema). Its first name is the account's display name.
CREATE FUNCTION create_inventory_for_user() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO inventories (owner_id, name) VALUES (NEW.id, NEW.display_name);
    RETURN NEW;
END;
$$;
CREATE TRIGGER users_create_inventory AFTER INSERT ON users
    FOR EACH ROW EXECUTE FUNCTION create_inventory_for_user();

-- Accounts made before this migration (instances updated from 0.1.0).
INSERT INTO inventories (owner_id, name)
SELECT id, display_name FROM users ORDER BY created_at, id;
