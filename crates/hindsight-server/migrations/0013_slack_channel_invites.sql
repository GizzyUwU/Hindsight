-- Who has been added to which Slack channel (see `slack_channels.rs`). A row means the bot
-- has asked Slack to add this account to this channel and won't ask again, whatever Slack
-- answered: someone who leaves a channel stays out of it. A row for an older Slack id
-- doesn't count, so an account whose Slack id changes is added again.
CREATE TABLE slack_channel_invites (
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    channel_id text NOT NULL,
    slack_id   text NOT NULL,            -- the Slack account that was added
    outcome    text NOT NULL,            -- 'invited', or Slack's answer, such as already_in_channel
    invited_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, channel_id)
);
