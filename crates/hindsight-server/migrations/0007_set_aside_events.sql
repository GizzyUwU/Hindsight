-- Events in a device's hash chain that no genuine client produces: dated before Hindsight
-- existed or more than a day ahead, numbers out of range, oversized fields, or an id the
-- device already sent (see `batches::set_aside_reason`). The event is sealed into the chain,
-- so refusing the upload would stop the device's uploads for good. Instead the upload is
-- accepted as usual and the event is kept here, not in `events`, so nothing counts it.
CREATE TABLE set_aside_events (
    device_id uuid NOT NULL,
    id        uuid NOT NULL,
    user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    batch_seq bigint NOT NULL,
    idx       integer NOT NULL CHECK (idx >= 0),            -- position in the batch
    reason    text NOT NULL,
    body      jsonb NOT NULL,                               -- the event exactly as hashed
    PRIMARY KEY (device_id, batch_seq, idx),
    FOREIGN KEY (device_id, batch_seq) REFERENCES chain_batches (device_id, seq) ON DELETE CASCADE
);
CREATE INDEX set_aside_events_device_id_idx ON set_aside_events (device_id, id);
