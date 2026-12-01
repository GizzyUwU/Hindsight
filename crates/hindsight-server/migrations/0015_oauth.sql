-- Hindsight as an OAuth 2.0 provider ("Sign in with Hindsight", see `oauth.rs`): program
-- sites let a person connect their account and pick projects. Authorization code flow with
-- PKCE, and refresh tokens. Only blake3 hashes of secrets, codes and tokens are kept.

CREATE TABLE oauth_apps (
    id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    client_id          text NOT NULL UNIQUE,                    -- hsc_<32 hex>
    client_secret_hash bytea CHECK (client_secret_hash IS NULL OR length(client_secret_hash) = 32),
    name               text NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    homepage_url       text CHECK (homepage_url LIKE 'https://%' OR homepage_url LIKE 'http://localhost%'),
    logo_url           text CHECK (logo_url LIKE 'https://%'),
    redirect_uris      text[] NOT NULL,
    allowed_scopes     text[] NOT NULL,
    -- Keeps a secret on its own server. Public apps (in a browser or on a phone) have none
    -- and must use PKCE.
    confidential       boolean NOT NULL,
    -- Set by an admin in the review panel. Only a confidential, verified app may be granted
    -- `admin`, which gives its tokens the review scopes in `admin_scopes`.
    verified           boolean NOT NULL DEFAULT false,
    admin_scopes       text[] NOT NULL DEFAULT '{}',
    owner_user_id      uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at         timestamptz NOT NULL DEFAULT now(),
    revoked_at         timestamptz,
    CHECK (confidential = (client_secret_hash IS NOT NULL))
);
CREATE INDEX oauth_apps_owner_idx ON oauth_apps (owner_user_id);

-- What each person has let each app do, so consent isn't asked again for the same scopes,
-- and Settings can list connected apps. Deleting it revokes the app's tokens.
CREATE TABLE oauth_grants (
    app_id     uuid NOT NULL REFERENCES oauth_apps (id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    scopes     text[] NOT NULL,
    granted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (app_id, user_id)
);
CREATE INDEX oauth_grants_user_idx ON oauth_grants (user_id);

-- Authorization codes: one use, 60 seconds.
CREATE TABLE oauth_codes (
    code_hash             bytea PRIMARY KEY CHECK (length(code_hash) = 32),
    app_id                uuid NOT NULL REFERENCES oauth_apps (id) ON DELETE CASCADE,
    user_id               uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    scopes                text[] NOT NULL,
    redirect_uri          text NOT NULL,
    code_challenge        text,                                  -- S256 only
    expires_at            timestamptz NOT NULL,
    used_at               timestamptz
);
CREATE INDEX oauth_codes_expires_idx ON oauth_codes (expires_at);

-- Access tokens (1 hour) with their refresh tokens (90 days). A refresh rotates the pair
-- into a new row of the same family; presenting a refresh token that was already used
-- revokes the whole family, as does presenting a code twice.
CREATE TABLE oauth_tokens (
    id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    family_id          uuid NOT NULL,
    app_id             uuid NOT NULL REFERENCES oauth_apps (id) ON DELETE CASCADE,
    user_id            uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code_hash          bytea,                                    -- the code the family began with
    access_hash        bytea NOT NULL UNIQUE CHECK (length(access_hash) = 32),
    refresh_hash       bytea NOT NULL UNIQUE CHECK (length(refresh_hash) = 32),
    scopes             text[] NOT NULL,
    access_expires_at  timestamptz NOT NULL,
    refresh_expires_at timestamptz NOT NULL,
    refreshed_at       timestamptz,                              -- its refresh token was used
    revoked_at         timestamptz,
    created_at         timestamptz NOT NULL DEFAULT now(),
    last_used_at       timestamptz
);
CREATE INDEX oauth_tokens_family_idx ON oauth_tokens (family_id);
CREATE INDEX oauth_tokens_grant_idx ON oauth_tokens (app_id, user_id);

ALTER TABLE review_access_log
    ADD CONSTRAINT review_access_log_oauth_token_fkey
    FOREIGN KEY (oauth_token_id) REFERENCES oauth_tokens (id) ON DELETE SET NULL;
