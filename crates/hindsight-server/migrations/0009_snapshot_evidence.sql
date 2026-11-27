-- Snapshot evidence. A snapshot's event may carry `blake3(salt || picture)` (its
-- `meta.evidence_hash`), so the server holds a commitment to the picture from the moment
-- the event arrives. When the device later shows the picture and its salt
-- (`POST /api/v1/evidence/reveal`) and the hash matches, the picture is kept here marked as
-- verified: it is the one taken when the snapshot was recorded. A full picture uploaded any
-- other way clears the mark.
ALTER TABLE snapshot_pictures ADD COLUMN verified_at timestamptz;

-- Whether the user's devices upload snapshot pictures. Off, only the commitment travels.
ALTER TABLE user_settings ADD COLUMN upload_pictures boolean NOT NULL DEFAULT true;
