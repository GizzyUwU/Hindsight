-- Server-wide settings that must survive restarts. `credit_rules` holds the crediting rules
-- (logic version and configured windows) that credited_minutes was last computed with; when
-- the running server's rules differ, it recomputes everyone's stored time.
CREATE TABLE server_state (
    key        text PRIMARY KEY,
    value      text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
