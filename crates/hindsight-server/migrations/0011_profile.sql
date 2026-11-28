-- Your profile, set in Settings: a picture, the country and time zone you choose, and when
-- you last changed your username (one change every 30 days).
--
-- The Slack name and picture are copied in once, when the account is made, rather than
-- looked up on every sign-in and page view. `slack_copied_at` is NULL for accounts made
-- before that; the first time their profile is read, it is copied then.
ALTER TABLE users
    ADD COLUMN avatar_url          text CHECK (avatar_url LIKE 'https://%'),
    ADD COLUMN country             text CHECK (country ~ '^[A-Z]{2}$'),
    ADD COLUMN timezone            text,
    ADD COLUMN username_changed_at timestamptz,
    ADD COLUMN slack_copied_at     timestamptz;
