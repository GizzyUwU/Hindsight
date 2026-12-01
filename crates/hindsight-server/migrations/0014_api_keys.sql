-- API keys people make in Settings to read their own time (`self:read`), which an admin can
-- promote in the review panel (Hindsight-Secrets) to read other people's, like Hackatime's
-- admin keys. The server only enforces scopes (`apikeys::SCOPES`); promotion is written
-- straight into these tables by the panel. Only a blake3 hash of each key is kept.
CREATE TABLE api_keys (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id        uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,   -- the owner
    name           text NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    token_hash     bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    token_preview  text NOT NULL,                                           -- hsk_1a2b…9z8y
    scopes         text[] NOT NULL,
    promoted_at    timestamptz,
    promoted_by    text,                                                    -- the admin's hca_id
    promote_reason text,
    expires_at     timestamptz,
    revoked_at     timestamptz,
    last_used_at   timestamptz,                                             -- at most once a minute
    created_at     timestamptz NOT NULL DEFAULT now()
);
-- A name is the owner's to reuse once the key that had it is revoked.
CREATE UNIQUE INDEX api_keys_user_name_key ON api_keys (user_id, name) WHERE revoked_at IS NULL;
CREATE INDEX api_keys_user_idx ON api_keys (user_id);

-- Everything that changed a key's reach, and who did it. Rows are only ever added.
CREATE TABLE api_key_audit (
    id            bigserial PRIMARY KEY,
    api_key_id    uuid NOT NULL REFERENCES api_keys (id) ON DELETE CASCADE,
    action        text NOT NULL
                  CHECK (action IN ('created', 'promoted', 'demoted', 'revoked', 'scopes_changed')),
    actor         text NOT NULL,                                -- an admin's hca_id, or 'owner'
    scopes_before text[],
    scopes_after  text[],
    reason        text,
    at            timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX api_key_audit_key_idx ON api_key_audit (api_key_id, at);

-- Every read of someone's data by a key or OAuth token that isn't theirs, shown to them in
-- Settings ("Who looked at your time"). `params` holds the projects and window asked for,
-- never an email or other lookup text.
CREATE TABLE review_access_log (
    id             bigserial PRIMARY KEY,
    user_id        uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,    -- whose data
    api_key_id     uuid REFERENCES api_keys (id) ON DELETE SET NULL,
    oauth_token_id uuid,                                                     -- see 0015
    endpoint       text NOT NULL,
    params         jsonb NOT NULL DEFAULT '{}',
    at             timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX review_access_log_user_idx ON review_access_log (user_id, at DESC);

-- "Share my time with Hack Club reviewers", on unless turned off in Settings. Off, promoted
-- keys learn only that it's off. `reviewer_notice_at` is when the dashboard last explained it.
ALTER TABLE users
    ADD COLUMN share_with_reviewers boolean NOT NULL DEFAULT true,
    ADD COLUMN reviewer_notice_at   timestamptz;
