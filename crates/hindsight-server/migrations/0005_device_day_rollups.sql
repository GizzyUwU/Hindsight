-- Finished days of each device, rolled up for the dashboard from its events
-- (`GET /api/v1/rollups`). Only a cache: any row can be dropped and is rebuilt on demand.
CREATE TABLE device_day_rollups (
    device_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    tz          text NOT NULL,                          -- the IANA zone the day is local to
    day         date NOT NULL,
    version     bigint NOT NULL,                        -- hindsight_core::rollup::VERSION
    rules       text NOT NULL,                          -- crediting rules fingerprint
    body        jsonb NOT NULL,
    computed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, tz, day)
);

-- Rollups load one device's events at a time.
CREATE INDEX events_device_ts_idx ON events (device_id, ts);
