-- The email on your Hack Club account, copied at each website sign-in, so Hack Club reviewers
-- (with a promoted key, see 0015) can find your account the way they find it on Hackatime.
-- It is never shown on a public page. Daemon sign-ins don't refresh it: the device-code flow
-- never talks to Hack Club Auth.
--
-- One account per address: when a second account signs in with an address another one holds,
-- the newer sign-in keeps it and the other's is cleared (see `auth::upsert_user`).
ALTER TABLE users
    ADD COLUMN email            text CHECK (email IS NULL OR (length(email) <= 320 AND email LIKE '%@%')),
    ADD COLUMN email_updated_at timestamptz;
CREATE UNIQUE INDEX users_email_lower_key ON users (lower(email)) WHERE email IS NOT NULL;
