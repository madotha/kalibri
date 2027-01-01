-- M4.2 accessory history (concept/data-model.md 3). Forward only. A released migration is never
-- edited.
--
-- The session lines that count for an accessory: those of the weapon it was on, on the day of
-- the session. The rule for the day stands here alone, so the item's count, its usage and the
-- periods cannot disagree:
--
-- - A period counts from its first to its last day, both included; an open one has no end.
-- - A day that two periods of one accessory cover (it moved that day) belongs to the one that
--   started last, so no shot counts twice.
-- - A session in the trash and a period on a weapon in the trash count for nothing.

CREATE VIEW mounted_lines AS
SELECT m.inventory_id, m.id AS mount_id, m.accessory_item_id, l.session_id, s.date, l.shots,
       l.approximate
FROM mounts m
JOIN items h ON h.id = m.host_item_id AND h.deleted_at IS NULL
JOIN session_lines l ON l.item_id = m.host_item_id AND l.inventory_id = m.inventory_id
JOIN range_sessions s ON s.id = l.session_id AND s.deleted_at IS NULL
WHERE s.date >= m.mounted_on
  AND (m.removed_on IS NULL OR s.date <= m.removed_on)
  AND NOT EXISTS (
      SELECT 1 FROM mounts n
      JOIN items nh ON nh.id = n.host_item_id AND nh.deleted_at IS NULL
      WHERE n.accessory_item_id = m.accessory_item_id
        AND n.mounted_on <= s.date
        AND (n.removed_on IS NULL OR s.date <= n.removed_on)
        AND (n.mounted_on, n.created_at, n.id) > (m.mounted_on, m.created_at, m.id));
