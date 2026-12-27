-- M0.12 single sign-on (OIDC), ported from Gefuel: links between accounts and identities of
-- the provider, and the sign-ins that are on their way through the provider.
-- Forward only. A released migration is never edited.

-- An identity is the pair (issuer, subject); it belongs to at most one account. It is linked
-- only by the account's user in Mehr → Sicherheit (after a step-up and a new sign-in at the
-- provider), never by matching e-mail addresses or names. Class C.
CREATE TABLE auth_identities (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    user_id        uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    issuer         text        NOT NULL CHECK (char_length(issuer) BETWEEN 1 AND 500),
    -- OpenID Connect allows at most 255 ASCII characters.
    subject        text        NOT NULL CHECK (char_length(subject) BETWEEN 1 AND 255),
    -- preferred_username or email from the last ID token: shown next to the link (a link to
    -- someone else's account would stand out), never used to find an account.
    display_label  text        CHECK (char_length(display_label) BETWEEN 1 AND 100),
    last_login_at  timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (issuer, subject)
);
CREATE INDEX auth_identities_user_id_idx ON auth_identities (user_id);

-- One row per redirect to the provider, deleted at the callback (or after 10 minutes).
-- Class C; nonce and PKCE verifier are single-use values of one flow, useless without the
-- code the provider gives the browser and the client secret.
CREATE TABLE login_flows (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    -- SHA-256 of the `state` sent to the provider.
    state_hash     bytea       NOT NULL UNIQUE CHECK (octet_length(state_hash) = 32),
    -- SHA-256 of the value of the flow cookie: the callback must come from the browser that
    -- started the flow (no sign-in CSRF with someone else's callback link).
    browser_hash   bytea       NOT NULL CHECK (octet_length(browser_hash) = 32),
    nonce          text        NOT NULL CHECK (char_length(nonce) BETWEEN 16 AND 200),
    pkce_verifier  text        NOT NULL CHECK (char_length(pkce_verifier) BETWEEN 43 AND 128),
    -- Where the app continues: a fixed list, never a URL from the request.
    return_to      text        NOT NULL CHECK (return_to IN ('/', '/security', '/setup')),
    -- login: sign in. link: a signed-in user links an identity to their account. step_up:
    -- a signed-in user confirms who they are at the provider. link and step_up ask the
    -- provider for a new sign-in (prompt=login, max_age=0). M0.13 adds sign-up with an
    -- invitation.
    purpose        text        NOT NULL CHECK (purpose IN ('login', 'link', 'step_up')),
    -- The signed-in user of a link or step_up flow (none for a sign-in).
    user_id        uuid        REFERENCES users (id) ON DELETE CASCADE,
    -- The session of the browser that started the flow: link and step_up act on it (the
    -- session cookie is SameSite=Strict and does not come along with the provider's
    -- redirect); a sign-in ends it. NULL once that session has ended.
    session_id     uuid        REFERENCES sessions (id) ON DELETE SET NULL,
    expires_at     timestamptz NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CHECK ((purpose = 'login') = (user_id IS NULL))
);
CREATE INDEX login_flows_expires_at_idx ON login_flows (expires_at);
CREATE INDEX login_flows_session_id_idx ON login_flows (session_id);
