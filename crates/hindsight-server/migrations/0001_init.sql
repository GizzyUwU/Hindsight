-- Hindsight central schema.
-- Raw events never reach the server: only per-minute totals and hash-chain heads.

CREATE TABLE users (
    id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    hca_id              text NOT NULL UNIQUE,          -- Hack Club Auth `sub` (e.g. ident!abc123)
    slack_id            text,
    username            text NOT NULL,
    display_name        text,
    verification_status text,
    public_profile      boolean NOT NULL DEFAULT false,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_username_lower_key ON users (lower(username));
CREATE INDEX users_slack_id_idx ON users (slack_id) WHERE slack_id IS NOT NULL;

CREATE TABLE devices (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         text NOT NULL,
    platform     text NOT NULL DEFAULT 'unknown',
    api_key_hash bytea NOT NULL UNIQUE,                 -- blake3(api key); the key is shown once
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz,
    revoked_at   timestamptz
);
CREATE INDEX devices_user_idx ON devices (user_id);

-- Pending device-code logins (RFC 8628 style).
CREATE TABLE device_codes (
    device_code_hash bytea PRIMARY KEY,                 -- blake3(device_code)
    user_code        text NOT NULL UNIQUE,
    device_name      text NOT NULL,
    platform         text NOT NULL DEFAULT 'unknown',
    user_id          uuid REFERENCES users (id) ON DELETE CASCADE,
    status           text NOT NULL DEFAULT 'pending'
                     CHECK (status IN ('pending', 'approved', 'denied', 'consumed')),
    expires_at       timestamptz NOT NULL,
    last_polled_at   timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX device_codes_expires_idx ON device_codes (expires_at);

CREATE TABLE projects (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name       text NOT NULL,
    repo_url   text,                                    -- optional git repository URL
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, name)
);

-- Per-minute credited time, partitioned by month on `minute`.
CREATE TABLE minute_buckets (
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    device_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    project_id  uuid NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    minute      timestamptz NOT NULL,                   -- aligned to the start of the minute (UTC)
    human_s     smallint NOT NULL DEFAULT 0 CHECK (human_s BETWEEN 0 AND 60),
    ai_s        smallint NOT NULL DEFAULT 0 CHECK (ai_s BETWEEN 0 AND 60),
    checkins    smallint NOT NULL DEFAULT 0 CHECK (checkins >= 0),
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, device_id, project_id, minute),
    CHECK (human_s + ai_s <= 60)
) PARTITION BY RANGE (minute);

-- Creates the partition covering the month that contains `month`. Idempotent.
CREATE FUNCTION ensure_minute_buckets_partition(month date) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    start_ts timestamptz := (date_trunc('month', month)::timestamp) AT TIME ZONE 'UTC';
    end_ts   timestamptz := ((date_trunc('month', month) + interval '1 month')::timestamp) AT TIME ZONE 'UTC';
    part     text := format('minute_buckets_%s', to_char(month, 'YYYY_MM'));
BEGIN
    EXECUTE format(
        'CREATE TABLE IF NOT EXISTS %I PARTITION OF minute_buckets FOR VALUES FROM (%L) TO (%L)',
        part, start_ts, end_ts
    );
END;
$$;

SELECT ensure_minute_buckets_partition((now() AT TIME ZONE 'UTC')::date);
SELECT ensure_minute_buckets_partition(((now() AT TIME ZONE 'UTC') + interval '1 month')::date);

CREATE INDEX minute_buckets_user_minute_idx ON minute_buckets (user_id, minute);

-- Latest (and historical) hash-chain heads reported by devices.
CREATE TABLE chain_heads (
    id            bigserial PRIMARY KEY,
    device_id     uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    seq           bigint NOT NULL CHECK (seq >= 1),
    hash          text NOT NULL CHECK (hash ~ '^[0-9a-f]{64}$'),
    event_count   bigint NOT NULL CHECK (event_count >= 0),
    last_event_ts timestamptz,
    received_at   timestamptz NOT NULL DEFAULT now(),  -- server clock, set on receipt
    UNIQUE (device_id, seq)
);

CREATE TABLE submissions (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    project_id    uuid REFERENCES projects (id) ON DELETE SET NULL,
    title         text NOT NULL,
    description   text,
    status        text NOT NULL DEFAULT 'draft'
                  CHECK (status IN ('draft', 'submitted', 'approved', 'rejected')),
    chain_head_id bigint REFERENCES chain_heads (id),   -- chain head frozen at submission time
    period_start  timestamptz,
    period_end    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    submitted_at  timestamptz,
    reviewed_at   timestamptz
);
CREATE INDEX submissions_user_idx ON submissions (user_id);

-- Evidence lives in object storage; Postgres keeps only the pointer.
CREATE TABLE evidence (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    submission_id uuid NOT NULL REFERENCES submissions (id) ON DELETE CASCADE,
    object_key    text NOT NULL,
    content_type  text,
    sha256        text CHECK (sha256 IS NULL OR sha256 ~ '^[0-9a-f]{64}$'),
    size_bytes    bigint CHECK (size_bytes IS NULL OR size_bytes >= 0),
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX evidence_submission_idx ON evidence (submission_id);
