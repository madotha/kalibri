-- M1.1 data key and key slots (concept/security-and-privacy.md 3.2, 3.3).
-- Forward only. A released migration is never edited.

-- The data key of the field encryption, never in clear: one row per way to open it.
-- `file`: wrapped with the key file (secrets/data_key or DATA_KEY), made at the first start.
-- `recovery`: wrapped with the recovery code of the kit; a new kit replaces it.
-- Both wrapping keys come from random secrets through HKDF-SHA-256, so `params` is empty;
-- a slot of another kind (a passphrase) would keep its key-derivation parameters there.
-- A technical table of at most two rows: the kind is its key.
CREATE TABLE key_slots (
    kind            text        PRIMARY KEY CHECK (kind IN ('file', 'recovery')),
    -- Format version 1 (one byte), then XChaCha20-Poly1305: 24-byte nonce, the 32-byte
    -- data key, 16-byte tag.
    wrapped_key     bytea       NOT NULL CHECK (octet_length(wrapped_key) = 73),
    params          jsonb       NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(params) = 'object'),
    created_at      timestamptz NOT NULL DEFAULT now(),
    -- Only for `recovery`: when an admin confirmed that the kit is stored away from the
    -- server. The first-run wizard cannot be finished before.
    confirmed_at    timestamptz CHECK (confirmed_at IS NULL OR kind = 'recovery')
);
