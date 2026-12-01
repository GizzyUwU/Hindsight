# Review API

How YSWS programs and review tools (Sidekick, Ari) read a Hindsight user's tracked time for
the projects they ship, the way they read Hackatime's admin API today. For "Sign in with
Hindsight" (a person connecting their own account to a program site), see
[oauth.md](oauth.md). For what this means for the people being reviewed, see
[privacy.md](privacy.md).

## Getting a key

1. Sign in at the Hindsight website, open **Settings → Developer**, and create an API key.
   It starts with `hsk_` and is shown once. A new key can only read its owner's own data
   (`self:read`).
2. Ask a Hindsight admin to **promote** it. In the review panel they pick the scopes below,
   an optional expiry and a reason. Every promotion, scope change, demotion and revocation
   is recorded with the admin who made it.

Send the key on every request:

```http
Authorization: Bearer hsk_0123…cdef
```

A key whose owner's account is put on hold keeps existing, but its elevated scopes stop
working (403) until the hold is lifted. Revoked or expired keys get 401.

An OAuth app that an admin verified can get the same scopes through the `admin` OAuth scope
(see [oauth.md](oauth.md#the-admin-scope)); its access tokens (`hso_…`) work everywhere a key
does.

## Scopes

| Scope | Who can give it | Lets the key |
|---|---|---|
| `self:read` | the owner | read the owner's own data at `/api/v1/my/*` |
| `users:lookup` | an admin | find accounts: `POST /users/lookup` |
| `review:time` | an admin | `GET /users/{id}/projects` and `/time` |
| `review:timeline` | an admin | `/spans`, `/days` (day or hour) and `/commits` |
| `review:flags` | an admin | `/flags`: held, and flag counts by category |
| `review:claims` | an admin | `POST /claims` and `GET /claims/{id}` |
| `review:events` | an admin (fraud team only) | `/timeline`: the event-level timeline |

A missing scope is a 403 naming it: `{"error": "this key needs the `review:time` scope"}`.

## Conventions

- Base URL: `https://<server>/api/review/v1`.
- Times are UTC, ISO 8601. Durations are whole seconds.
- `start` and `end` take RFC 3339 times (`2026-11-30T14:00:00Z`) or dates (`2026-11-30`; an
  end date includes that whole day). Windows are at most 366 days. Without them, `/time`
  covers the last 366 days and the others the last 7.
- Project names match ignoring case and surrounding spaces; answers spell them the way you
  did. `projects=` takes a comma-separated list (up to 50); `project=` takes one.
- `{id}` is a Hindsight user id, a Hack Club Auth id (`ident!…`), a Slack id (`U…`) or a
  username. Never an email: look those up with `POST /users/lookup`, so addresses stay out
  of URLs and logs.
- Bad input is a 400 with `{"error": "…"}` saying what's wrong. An unknown user is a 404.

### Sharing and holds

Every answer about a user carries `sharing`, `user_id` and `held`:

```json
{ "sharing": true, "user_id": "0190…", "held": false, … }
```

People can turn off **Share my time with Hack Club reviewers** in Settings (it's on unless
they do). Then the answer is exactly `{ "sharing": false }`, with a 200, so you know to ask
them rather than treat them as missing. Accounts on hold for review are readable like any
other and marked `"held": true`.

Every request about a user is logged, with the key or app, what it asked for (projects and
window; for lookups only *how* the user was found, never the email), and when. Hindsight's
admins can see who read whom in the review panel.

### Rate limits

Each key or token gets 120 requests a minute. Past that: `429 Too Many Requests` with a
`Retry-After` header in seconds.

## Endpoints

### `GET /check`

What the key is and can do. Any key works.

```json
{
  "kind": "api_key",
  "name": "Sidekick",
  "owner": { "id": "0190…", "username": "sidekick_bot" },
  "scopes": ["self:read", "users:lookup", "review:time", "review:timeline"],
  "expires_at": null,
  "owner_held": false,
  "rate_limit_per_minute": 120
}
```

### `POST /users/lookup` (`users:lookup`)

Body: exactly one of `email`, `hca_id`, `slack_id`, `username`.

```http
POST /api/review/v1/users/lookup
Content-Type: application/json

{ "email": "orpheus@hackclub.com" }
```

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "id": "0190…", "username": "orpheus", "hca_id": "ident!abc123",
  "slack_id": "U062UG485EE", "timezone": "Europe/Warsaw",
  "created_at": "2026-09-01T10:00:00Z",
  "devices": 2,
  "tools_seen": ["claude_code", "editor", "git"],
  "open_flag_count": 0
}
```

Emails match ignoring case. People's emails come from their Hack Club account at their last
website sign-in, so someone who has only ever signed in from the app has none yet; look them
up by `hca_id` or `slack_id` instead. `open_flag_count` is `null` on a server without the
review panel.

### `GET /users/{id}/projects` (`review:time`)

Every project with credited time, all time, most recently worked on first.

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "projects": [
    {
      "name": "hindsight", "repo_url": null,
      "first_minute": "2026-10-02T09:14:00Z", "last_minute": "2026-11-30T18:03:00Z",
      "hands_on_s": 81240, "watching_s": 30060, "effort_s": 111300,
      "unattended_s": 9120, "checkins": 41
    }
  ]
}
```

`name` is `null` for time with no project.

### `GET /users/{id}/time?projects=a,b&start=&end=` (`review:time`)

The time for a ship. With `projects`, the total is those projects' alone; without, every
project with time in the window.

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "start": "2026-11-01T00:00:00Z", "end": "2026-12-01T00:00:00Z",
  "rules_version": "v12.3 window=35 confirm=20 contribution=300",
  "computed_at": "2026-11-30T18:04:11Z",
  "final": true,
  "total": {
    "hands_on_s": 45000, "watching_s": 12000, "effort_s": 57000,
    "unattended_s": 3000, "checkins": 22,
    "code_by_you_pct": 38, "lines_typed": 912, "lines_not_typed": 1488,
    "rework_rounds": 17, "failures_steered": 6,
    "ai_code_kept": { "checked": 1400, "kept": 1150, "pct": 82 },
    "languages": { "Rust": 41000, "TypeScript": 16000 },
    "commits": 64
  },
  "projects": [
    { "name": "Hindsight", "found": true, "hands_on_s": 45000, "…": "same fields as total" },
    { "name": "typo-project", "found": false, "hands_on_s": 0, "…": "zeros" }
  ]
}
```

- **Effort** (`effort_s` = Hands-on + Watching) is what counts. Unattended agent time is
  shown, never counted. [how-it-works.md](how-it-works.md) has the rules.
- `found` is false when the user has no project by that name.
- The work figures (`code_by_you_pct` and below) come from whole UTC days touching the
  window, as on the dashboard. They describe how the work went and never change the time.
- `rules_version` names the crediting rules. When they change, the server recomputes
  everyone's history, so the same window can give different numbers afterwards; a claim
  freezes them (below).

#### `final` and caching

Time can still change for a while after it happens: a device uploads once it's back online,
and a new event can end an agent run that started hours earlier. `final` is true once every
device the user has signed in has sealed an upload receipt at least 6 hours and 20 minutes
after `end`. From then on no event can count toward the window: an event sealed after a
receipt can't be dated more than 20 minutes before it, and no event changes credit more than
6 hours back. (A computer that signs in for the first time later could still add time; the
fraud checks look for exactly that.)

Responses carry an `ETag`; send it back as `If-None-Match` to get a `304` when nothing
changed. Final windows are sent with `Cache-Control: private, max-age=86400`, others with
`private, no-cache`.

### `GET /users/{id}/spans?project=&start=&end=` (`review:timeline`)

Contiguous credited minutes, per project, with Hackatime's span field names.

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "start": "2026-11-24T00:00:00Z", "end": "2026-12-01T00:00:00Z",
  "spans": [
    {
      "start_time": "2026-11-30T14:02:00Z", "end_time": "2026-11-30T15:41:00Z",
      "duration": 5520, "hands_on_s": 4100, "watching_s": 1420, "project": "hindsight"
    }
  ]
}
```

`duration` is the credited seconds inside the span, which can be less than its length.

### `GET /users/{id}/days?granularity=day|hour&projects=&start=&end=&tz=` (`review:timeline`)

Time per day or per hour, per project, for heatmaps. `tz` is an IANA zone (default `UTC`)
that decides where days and hours start.

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "start": "…", "end": "…", "granularity": "hour", "tz": "Europe/Warsaw",
  "buckets": [
    {
      "date": "2026-11-30T15:00", "start": "2026-11-30T14:00:00Z",
      "total": { "hands_on_s": 2400, "watching_s": 900, "effort_s": 3300, "unattended_s": 0, "checkins": 1 },
      "projects": [ { "name": "hindsight", "hands_on_s": 2400, "…": "…" } ]
    }
  ]
}
```

### `GET /users/{id}/commits?project=&start=&end=` (`review:timeline`)

Commit markers, never messages or diffs.

```json
{
  "sharing": true, "user_id": "0190…", "held": false, "start": "…", "end": "…",
  "commits": [
    {
      "time": "2026-11-30T15:39:12Z", "project": "hindsight", "branch": "main",
      "hash": "a1b2c3d", "files_changed": 4, "lines_added": 120, "lines_removed": 31,
      "lines_typed": 48, "by_agent": false
    }
  ]
}
```

`lines_typed` counts the added lines typed by hand in an editor with the Hindsight
extension; `by_agent` marks commits made from inside an agent (Claude Code, Codex…).

### `GET /users/{id}/flags` (`review:flags`)

Counts of review flags by category, never what the checks found.

```json
{ "sharing": true, "user_id": "0190…", "held": false,
  "open": { "backdated": 1 }, "resolved": { "borrowed": 2 } }
```

### `GET /users/{id}/timeline?date=YYYY-MM-DD&limit=&offset=` (`review:events`)

One UTC day's events, oldest first, for the fraud team. `limit` is 1–2000 (default 500);
page with `offset` while `has_more` is true.

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "date": "2026-11-30", "limit": 500, "offset": 0, "has_more": false,
  "events": [
    { "id": "0193…", "time": "2026-11-30T14:02:11Z", "type": "prompt_submitted",
      "tool": "claude_code", "agent": true, "project": "hindsight",
      "text_len": 412, "typed_permille": 1000 },
    { "id": "0193…", "time": "2026-11-30T14:02:40Z", "type": "user_active",
      "tool": "daemon", "agent": false, "app": "Terminal" }
  ]
}
```

Each event carries what happened and how much: kind, time, source, project, app, tool name,
language, lengths, line and token counts, durations, whether a tool call failed. Never any
text: no answers to Byte or notes (a check-in shows only `checkin_kind`), no branch names, no
keyed hashes. Fields without a value are left out.

### Claims: `POST /claims`, `GET /claims/{id}` (`review:claims`)

A claim freezes the time behind a ship when your program records it, signed so it can be
checked later.

```http
POST /api/review/v1/claims
Content-Type: application/json

{
  "user": "U062UG485EE",
  "external_ref": "ship-8812",
  "projects": ["Hindsight"],
  "start": "2026-11-01", "end": "2026-11-30",
  "hours_claimed": 15.5
}
```

```json
{
  "sharing": true, "user_id": "0190…", "held": false,
  "id": "4c1e…",
  "claim": {
    "version": 1, "issuer": "https://hindsight.example.com",
    "claim_id": "4c1e…", "user_id": "0190…", "external_ref": "ship-8812",
    "projects": ["Hindsight"],
    "period_start": "2026-11-01T00:00:00Z", "period_end": "2026-12-01T00:00:00Z",
    "hours_claimed": 15.5,
    "totals": { "…": "the /time answer for these projects and window" },
    "rules_version": "v12.3 …",
    "chain_heads": { "<device id>": { "seq": 812, "hash": "9f3a…" } },
    "created_at": "2026-12-01T09:00:00.123456Z",
    "created_by": { "kind": "api_key", "name": "Summer of Making" }
  },
  "payload": "{\"chain_heads\":{…},\"claim_id\":\"4c1e…\",…}",
  "signature": "base64…",
  "public_key_url": "https://hindsight.example.com/.well-known/hindsight-claims.pub"
}
```

- `payload` is exactly what was signed: `claim` as JSON with its keys sorted and no
  whitespace. `signature` is ed25519 over those bytes, base64. Verify against the PEM at
  `/.well-known/hindsight-claims.pub`, for example with Node:
  `crypto.verify(null, Buffer.from(payload), publicKeyPem, Buffer.from(signature, "base64"))`.
- `chain_heads` pins each device's hash chain at that moment, so the events behind the
  claim can be checked against later uploads.
- One claim per user and `external_ref`; a second is a 409 naming the first.
- `GET /claims/{id}` returns the same record plus `still_matches`: whether working the time
  out again now gives the same figures. The frozen `totals` never change; `still_matches`
  turns false if late uploads or a rules change moved the numbers since.
- The user sees each claim on the project's page: "Shipped to Summer of Making with 15h 30m"
  (the name is your key's or app's).

## Your own data: `/api/v1/my/*`

With a key that has `self:read` (any key a person makes) or an OAuth token with
`projects:read` / `time:read`, these return the shapes above for the caller's own account,
without `sharing`:

| Endpoint | Scope (or `self:read`) |
|---|---|
| `GET /api/v1/my/projects` | `projects:read` |
| `GET /api/v1/my/time?projects=&start=&end=` | `time:read` |
| `GET /api/v1/my/spans?project=&start=&end=` | `time:read` |
| `GET /api/v1/my/days?granularity=&projects=&start=&end=&tz=` | `time:read` |

## For the Sidekick and Ari maintainers

Hindsight can sit next to Hackatime as a second time source. What each Hackatime admin call
maps to:

| Hackatime (admin token) | Hindsight (promoted key) |
|---|---|
| user lookup: `get_user_by_email` | `POST /users/lookup` `{ "email": … }` |
| user lookup: `lookup_slack_uid` | `POST /users/lookup` `{ "slack_id": … }`, or use the Slack id directly as `{id}` |
| `user/info` (trust level, time zone) | the lookup answer: `timezone`, `held`, `open_flag_count`; details with `/flags` |
| `user/projects` (names, first/last heartbeat) | `GET /users/{id}/projects` (`first_minute`, `last_minute`) |
| `user/heartbeats` (paginated) | `GET /users/{id}/timeline?date=` (events, paginated with `limit`/`offset`/`has_more`) |
| `timeline` (per-day spans, commit markers) | `GET /users/{id}/spans` + `GET /users/{id}/commits`, or `/days` for totals |
| public `heartbeats/spans` | `GET /users/{id}/spans` (same field names) |
| public `projects/details` | `GET /users/{id}/time?projects=…` |

Differences worth knowing:

- Programs send an `authorId` that is a Slack id or a Hack Club `ident!…` id. Both work as
  `{id}` as they are.
- Hindsight's time is **Effort** (Hands-on + Watching), not heartbeat time. Use `effort_s`
  where you use Hackatime's total seconds; `hands_on_s` is the part typed or prompted by
  hand.
- A user with sharing off answers `{ "sharing": false }`: show "asked not to share" and ask
  them, rather than "no Hindsight account".
- `final` tells you when a window's numbers stop moving. Freeze a ship with
  `POST /claims` when your program records it, and store the claim id.

**Sidekick** would need an `integrations/hindsight.ts` next to its Hackatime integration
(base URL and key from config; lookup by the author's Slack or `ident!` id, then `/time` for
the ship's projects and window, then `POST /claims` when the ship is recorded), and a
Hindsight card next to the Hackatime one showing Effort, Hands-on, Watching, `final`, `held`
and the claim's `still_matches`.

**Ari** would need a Hindsight source in `ari-webhooks`' enrich step: look the author up
(email first, as it does with Hackatime, then Slack id), and add `/time` per project plus
`/spans` (its span code can read them as they are) and `/days?granularity=hour` for its
heatmap and hourly breakdown.
