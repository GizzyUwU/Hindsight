-- Claims: the time behind a ship, frozen and signed when a program records it (see
-- `claims.rs`). Not the old `submissions` table: that one holds a single project and no
-- totals, and nothing writes it.
CREATE TABLE claims (
    id              uuid PRIMARY KEY,
    user_id         uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_by_key  uuid REFERENCES api_keys (id) ON DELETE SET NULL,
    created_by_app  uuid REFERENCES oauth_apps (id) ON DELETE SET NULL,
    created_by_name text NOT NULL,                       -- the program, as the owner sees it
    external_ref    text CHECK (length(external_ref) <= 200),   -- the program's ship id
    projects        text[] NOT NULL,
    period_start    timestamptz NOT NULL,
    period_end      timestamptz NOT NULL,
    hours_claimed   double precision CHECK (hours_claimed >= 0),
    totals          jsonb NOT NULL,                      -- the /time answer, as frozen
    rules_version   text NOT NULL,
    chain_heads     jsonb NOT NULL,                      -- device id -> newest batch seq and hash
    payload         text NOT NULL,                       -- exactly what was signed
    signature       text NOT NULL,                       -- ed25519 over payload, base64
    created_at      timestamptz NOT NULL
);
CREATE INDEX claims_user_idx ON claims (user_id, created_at DESC);
CREATE UNIQUE INDEX claims_ref_key ON claims (user_id, external_ref) WHERE external_ref IS NOT NULL;
