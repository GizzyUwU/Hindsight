-- An event can reach the server from two devices: logging in again re-uploads the whole
-- history under a new device, and a copied data folder uploads it from another computer.
-- The server counts each event id once, so what a device's rollup holds depends on which
-- device is looking (it leaves out the viewer's own copies). The cache is only a cache:
-- drop it and key it by viewer too.
DROP TABLE device_day_rollups;

CREATE TABLE device_day_rollups (
    viewer_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    device_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    tz          text NOT NULL,                          -- the IANA zone the day is local to
    day         date NOT NULL,
    version     bigint NOT NULL,                        -- hindsight_core::rollup::VERSION
    rules       text NOT NULL,                          -- crediting rules fingerprint
    body        jsonb NOT NULL,
    computed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (viewer_id, device_id, tz, day)
);

-- Finding the other copies of an event.
CREATE INDEX events_user_id_idx ON events (user_id, id);
