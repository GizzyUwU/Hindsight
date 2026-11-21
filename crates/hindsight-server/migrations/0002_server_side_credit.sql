-- Devices upload their hash-chained event batches; the server verifies the chain and
-- computes credited time itself. Events carry no content: no prompt text, code, file paths
-- or command lines, only kinds, timestamps, lengths and keyed hashes.

-- One row per uploaded batch. A batch is accepted only if it links onto the previous one.
CREATE TABLE chain_batches (
    device_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    seq         bigint NOT NULL CHECK (seq >= 1),
    prev_hash   bytea NOT NULL CHECK (length(prev_hash) = 32),
    hash        bytea NOT NULL CHECK (length(hash) = 32),
    event_count integer NOT NULL CHECK (event_count >= 0),
    received_at timestamptz NOT NULL DEFAULT now(),       -- server clock, set on receipt
    PRIMARY KEY (device_id, seq)
);

CREATE TABLE events (
    device_id uuid NOT NULL,
    id        uuid NOT NULL,
    user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    batch_seq bigint NOT NULL,
    idx       integer NOT NULL CHECK (idx >= 0),           -- position in the batch (hashed order)
    ts        timestamptz NOT NULL,
    body      jsonb NOT NULL,                              -- the event exactly as hashed
    PRIMARY KEY (device_id, id),
    UNIQUE (device_id, batch_seq, idx),
    FOREIGN KEY (device_id, batch_seq) REFERENCES chain_batches (device_id, seq) ON DELETE CASCADE
);
CREATE INDEX events_user_ts_idx ON events (user_id, ts);

-- Time per user, project and minute, computed by the server from all of a user's devices.
CREATE TABLE credited_minutes (
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    project_id   uuid NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    minute       timestamptz NOT NULL,                     -- start of the minute (UTC)
    hands_on_s   smallint NOT NULL DEFAULT 0 CHECK (hands_on_s BETWEEN 0 AND 60),
    watching_s   smallint NOT NULL DEFAULT 0 CHECK (watching_s BETWEEN 0 AND 60),
    unattended_s smallint NOT NULL DEFAULT 0 CHECK (unattended_s BETWEEN 0 AND 60),
    checkins     smallint NOT NULL DEFAULT 0 CHECK (checkins >= 0),
    computed_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, project_id, minute),
    CHECK (hands_on_s + watching_s <= 60)
);
CREATE INDEX credited_minutes_user_minute_idx ON credited_minutes (user_id, minute);

COMMENT ON TABLE minute_buckets IS
    'Legacy: totals computed by clients before migration 0002. No longer written or read; '
    'credited_minutes replaces it. Kept so no data is dropped.';
