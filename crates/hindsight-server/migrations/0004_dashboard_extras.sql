-- What the dashboard shows that events don't carry, uploaded by devices with
-- `PUT /api/v1/extras`. Counts and the user's own text only: the keyed line hashes behind
-- the kept-code counts, and where each repo lives, stay on the device.

-- Agent-written lines per device, project and hour, checked a week later. Each upload
-- replaces the device's rows.
CREATE TABLE kept_lines (
    device_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    project_id  uuid NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    hour        timestamptz NOT NULL,                   -- start of the hour (UTC)
    lines       integer NOT NULL CHECK (lines >= 0),
    kept        integer NOT NULL CHECK (kept >= 0 AND kept <= lines),
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, project_id, hour)
);
CREATE INDEX kept_lines_user_hour_idx ON kept_lines (user_id, hour);

-- One summary per local day, from whichever device wrote it first.
CREATE TABLE day_summaries (
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    day        date NOT NULL,
    text       text NOT NULL,
    device_id  uuid REFERENCES devices (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, day)
);

-- Dashboard settings, from the device that last changed them.
CREATE TABLE user_settings (
    user_id          uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    plan_monthly_usd double precision CHECK (plan_monthly_usd IS NULL OR plan_monthly_usd >= 0),
    summaries        boolean NOT NULL DEFAULT true,
    changed_at       timestamptz NOT NULL,                -- device clock; '-infinity' if never
    updated_at       timestamptz NOT NULL DEFAULT now()   -- server clock
);
