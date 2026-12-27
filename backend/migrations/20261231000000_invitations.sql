-- M0.13 invitations and users, ported from Gefuel 0.13.2: invitations to the instance (admins
-- only), sign-up through the identity provider with an invitation, and the last activity of
-- every user (admin user list). Without Gefuel's invitations to vehicles (Kalibri shares
-- nothing).
-- Forward only. A released migration is never edited.

-- An invitation is a link with a random token (32 bytes); only its SHA-256 is stored.
-- Single use (accepted_at), revocable (revoked_at), valid until expires_at (7 days). Class C.
CREATE TABLE invitations (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    token_hash   bytea       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    -- Who the admin meant it for, so the list of open invitations can be told apart.
    -- Shown to admins only, never on the invitation page.
    note         text        CHECK (char_length(note) BETWEEN 1 AND 100),
    -- The inviter's open invitations go with the inviter.
    created_by   uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires_at   timestamptz NOT NULL,
    accepted_at  timestamptz,
    accepted_by  uuid        REFERENCES users (id) ON DELETE SET NULL,
    revoked_at   timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (accepted_at IS NULL OR revoked_at IS NULL)
);
CREATE INDEX invitations_created_by_idx ON invitations (created_by);
CREATE INDEX invitations_open_idx ON invitations (expires_at)
    WHERE accepted_at IS NULL AND revoked_at IS NULL;

-- Sign-up through the identity provider with an invitation: the flow remembers the
-- invitation and the username and display name the person chose on the invitation page
-- (the display name may be left empty: the callback then uses the provider's name, else the
-- username). The invitation is used only at the callback, when the account is created.
ALTER TABLE login_flows
    ADD COLUMN invitation_id       uuid REFERENCES invitations (id) ON DELETE CASCADE,
    ADD COLUMN signup_username     text CHECK (signup_username ~ '^[a-z0-9._-]{1,64}$'),
    ADD COLUMN signup_display_name text CHECK (char_length(signup_display_name) BETWEEN 1 AND 100);
ALTER TABLE login_flows DROP CONSTRAINT login_flows_purpose_check;
ALTER TABLE login_flows ADD CONSTRAINT login_flows_purpose_check
    CHECK (purpose IN ('login', 'link', 'step_up', 'signup'));
ALTER TABLE login_flows DROP CONSTRAINT login_flows_return_to_check;
ALTER TABLE login_flows ADD CONSTRAINT login_flows_return_to_check
    CHECK (return_to IN ('/', '/security', '/setup', '/admin', '/invite'));
-- Nobody is signed in at a sign-in or a sign-up; link and step_up belong to a user.
ALTER TABLE login_flows DROP CONSTRAINT login_flows_check;
ALTER TABLE login_flows ADD CONSTRAINT login_flows_user_check
    CHECK ((purpose IN ('login', 'signup')) = (user_id IS NULL));
ALTER TABLE login_flows ADD CONSTRAINT login_flows_signup_check
    CHECK ((purpose = 'signup') = (invitation_id IS NOT NULL AND signup_username IS NOT NULL));

-- When the user last used the app: the newest use of any of their sessions, kept when the
-- session ends. Written by the trigger below, which runs when a session starts and when its
-- use is recorded (at most once a minute per session). Best effort: while another
-- transaction holds the user's row (a password change, an admin action), the record is
-- skipped instead of waiting, so the trigger never takes part in a deadlock; the next use a
-- minute later records it. Class C.
ALTER TABLE users ADD COLUMN last_active_at timestamptz;

-- updated_at follows changes to the account, not activity: the trigger fires only for
-- updates that name an account column (not last_active_at). A new column of users must be
-- added to this list.
DROP TRIGGER users_updated_at ON users;
CREATE TRIGGER users_updated_at BEFORE UPDATE OF
    username, display_name, email, password_hash, must_change_password, is_admin, language,
    color_mode, password_changed_at, disabled_at
    ON users FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE FUNCTION users_record_activity() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE users SET last_active_at = NEW.last_seen_at
    WHERE id = (SELECT id FROM users
                WHERE id = NEW.user_id
                  AND (last_active_at IS NULL OR last_active_at < NEW.last_seen_at)
                FOR NO KEY UPDATE SKIP LOCKED);
    RETURN NULL;
END;
$$;
CREATE TRIGGER sessions_record_activity
    AFTER INSERT OR UPDATE OF last_seen_at ON sessions
    FOR EACH ROW WHEN (NEW.state = 'active') EXECUTE FUNCTION users_record_activity();

UPDATE users u SET last_active_at = s.last_seen
FROM (SELECT user_id, max(last_seen_at) AS last_seen FROM sessions
      WHERE state = 'active' GROUP BY user_id) s
WHERE s.user_id = u.id;
