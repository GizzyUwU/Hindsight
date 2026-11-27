-- A held account: its owner still sees all of their own data, but nobody else sees any of it,
-- whatever `public_profile` says, and it can't submit. The review panel (in the private
-- repository) sets and clears it and keeps why; this server only knows that it is held.
ALTER TABLE users ADD COLUMN held_at timestamptz;
