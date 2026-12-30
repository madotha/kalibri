-- Defective rounds in a session line (concept/data-model.md 5): rounds that did not fire or
-- could not be used. They leave the stock as part of the line's `consumed` (booked with its
-- `session` movements, so they cost like fired rounds) but are no shots: they do not count for
-- the weapon. Forward only. A released migration is never edited.
--
-- The defaults keep every existing line valid (no defective rounds, no cause). `consumed`
-- always includes the defective rounds (`calc::consumed`); also a line of foreign ammunition,
-- which books nothing, records them for information.

ALTER TABLE session_lines
    ADD COLUMN defective    integer NOT NULL DEFAULT 0,
    -- Why they failed; null: the cause is unknown.
    ADD COLUMN defect_cause text CHECK (char_length(defect_cause) BETWEEN 1 AND 200),
    ADD CONSTRAINT session_lines_defective_in_consumed CHECK (defective BETWEEN 0 AND consumed),
    ADD CONSTRAINT session_lines_defect_cause_needs_count CHECK (defect_cause IS NULL OR defective > 0);

-- The defective rounds of a product (its page): lines that name defective rounds.
CREATE INDEX session_lines_defective_idx ON session_lines (ammo_type_id)
    WHERE defective > 0 AND ammo_type_id IS NOT NULL;
