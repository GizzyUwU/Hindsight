-- Snapshot pictures, so the website can show them. The daemon uploads each picture the app
-- saved (a thumbnail and the full capture, one request each) and removes it here when it is
-- deleted on the computer that took it. Only the user who took them can read them.
CREATE TABLE snapshot_pictures (
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    ts          bigint NOT NULL,                        -- the snapshot's time, unix ms
    device_id   uuid NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    thumb_jpeg  bytea,
    full_jpeg   bytea,
    uploaded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, ts)
);
