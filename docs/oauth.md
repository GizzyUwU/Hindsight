# Sign in with Hindsight (OAuth 2.0)

Program sites can let people connect their Hindsight account and share their projects and
tracked time, using the standard OAuth 2.0 authorization code flow with PKCE. For reviewers
reading anyone's time with a promoted key, see [review-api.md](review-api.md).

The server publishes its metadata (RFC 8414) at
`/.well-known/oauth-authorization-server`.

## Registering an app

Sign in on the Hindsight website, open **Settings → OAuth apps** and press **New app**:

- **Name** and **homepage**: shown on the consent page.
- **Picture**: on the app's page, click its tile to upload one (PNG, JPEG or WebP, 256 KB at
  most, square looks best). It's shown on the consent page and in people's Connected apps,
  and anyone can load it. `PUT /api/v1/oauth/apps/{id}/logo` with the image as the body does
  the same; `DELETE` puts the initial back.
- **Redirect URIs**, one per line: where people are sent back. They must be `https://`
  (or `http://localhost` / `127.0.0.1` while developing), and the `redirect_uri` you send
  must match one exactly.
- Apps made in Settings are **confidential**: they run on a server and keep a client
  secret. A **public** app (in a browser, on a phone, a CLI) has no secret and must use
  PKCE; make one with `POST /api/v1/oauth/apps` and `"confidential": false`.

You get a `client_id` (`hsc_` and 32 hex characters) and, for a confidential app, a
`client_secret` (`hss_` and 64 hex characters), shown once. "New secret" makes another and
retires the old one at once. Deleting the app signs everyone out of it. You can have 10 apps.

Each app has a page of its own in Settings, where you change its name, homepage and redirect
URIs (`PATCH /api/v1/oauth/apps/{id}` with all three; a verified app keeps the name and
homepage an admin checked). **Test sign-in** there opens the app's real consent page with
`&test=1`: only the app's maker may use it, and pressing Allow makes no grant and no code
and sends nothing to the app. Hindsight shows what the app would have got instead: the
redirect, what `/oauth/userinfo` answers about you, and what else it could read.

New apps are **unverified**: their consent page says so. A Hindsight admin can verify an app
in the review panel.

## Scopes

| Scope | The consent page says | Lets the app |
|---|---|---|
| `profile` | See your username, display name and picture | `GET /oauth/userinfo` |
| `email` | See your email address | the `email` claim of `/oauth/userinfo` |
| `projects:read` | See your projects and the total time on each | `GET /api/v1/my/projects` |
| `time:read` | See your tracked time, work sessions and time per day | `GET /api/v1/my/time`, `/spans`, `/days` |
| `admin` | Review other people's tracked time, as a Hack Club reviewer | the Review API, see below |

Ask for scopes space-separated; with none, you get `profile`. The `/api/v1/my/*` answers are
the Review API's shapes for the signed-in person (see
[review-api.md](review-api.md#your-own-data-apiv1my)).

### The `admin` scope

Only a **confidential** app that an admin **verified** can be granted `admin` (as on
Hackatime), and only after an admin allows it on the app. The admin also picks which review
scopes it carries (`users:lookup`, `review:time`, …). A token with `admin` then works on the
Review API with exactly those. If the app stops being verified or confidential, those
scopes stop working at once.

## The flow

### 1. Send the person to authorize

```
GET /oauth/authorize
  ?response_type=code
  &client_id=hsc_…
  &redirect_uri=https://program.example/auth/hindsight/callback
  &scope=profile projects:read time:read
  &state=<random, checked on the way back>
  &code_challenge=<base64url(sha256(verifier))>
  &code_challenge_method=S256
```

- Signed out, they sign in with Hack Club first and come straight back.
- They see your app's name, whether it's verified, and one line per scope, then **Allow** or
  **Cancel**. If they already allowed the same scopes, the page is skipped.
- PKCE: `S256` only (`plain` is refused). Required for public apps, recommended for all.
  The verifier is 43–128 characters of `A-Z a-z 0-9 - . _ ~`.
- An unknown `client_id` or a `redirect_uri` that wasn't registered shows an error page
  and never redirects. Other problems redirect back with `error` (`invalid_request`,
  `invalid_scope`, `unsupported_response_type`) and `error_description`.

### 2. They come back

Allowed: `https://program.example/auth/hindsight/callback?code=…&state=…`. Cancelled:
`?error=access_denied&state=…`. Check `state`.

### 3. Trade the code for tokens

```http
POST /oauth/token
Content-Type: application/x-www-form-urlencoded
Authorization: Basic base64(client_id:client_secret)

grant_type=authorization_code&code=…&redirect_uri=https://program.example/auth/hindsight/callback&code_verifier=…
```

Confidential apps authenticate with `client_secret_basic` (above) or `client_secret_post`
(`client_id` and `client_secret` in the body). Public apps send `client_id` in the body and
the `code_verifier`.

```json
{
  "access_token": "hso_…",
  "token_type": "Bearer",
  "expires_in": 3600,
  "refresh_token": "hsr_…",
  "scope": "profile projects:read time:read"
}
```

A code lasts 60 seconds and works once. Trading a code a second time fails and also revokes
the tokens it was first traded for, in case someone else got hold of it.

### 4. Call the API

```http
GET /api/v1/my/time?projects=my-ship&start=2026-11-01&end=2026-11-30
Authorization: Bearer hso_…
```

### 5. Refresh

```http
POST /oauth/token
Content-Type: application/x-www-form-urlencoded
Authorization: Basic base64(client_id:client_secret)

grant_type=refresh_token&refresh_token=hsr_…
```

Every refresh returns a new access token **and** a new refresh token; the old pair stops
working. Presenting a refresh token that was already used revokes the whole chain of tokens
it belongs to (someone else may hold a copy), and the person has to authorize again. You may
narrow the scopes with `scope=`, never widen them.

### Errors

The token and revoke endpoints answer errors as RFC 6749 says:

```json
{ "error": "invalid_grant", "error_description": "the code is unknown or was already used" }
```

`invalid_client` comes with a 401 and `WWW-Authenticate: Basic`; the rest with a 400:
`invalid_request`, `invalid_grant`, `invalid_scope`, `unsupported_grant_type`.

## Token lifetimes

| Token | Prefix | Lasts |
|---|---|---|
| Authorization code | (none) | 60 seconds, one use |
| Access token | `hso_` | 1 hour |
| Refresh token | `hsr_` | 90 days, one use (rotated) |

Only blake3 hashes of codes, tokens and client secrets are stored. Each token gets 120
requests a minute, then `429` with `Retry-After`.

## Other endpoints

- `POST /oauth/revoke` (RFC 7009): `token=…` with your client authentication. Revoking either
  token of a pair revokes its whole chain. Always 200.
- `GET /oauth/userinfo` with `profile` and/or `email`:

  ```json
  { "sub": "0190…", "id": "0190…", "username": "orpheus", "preferred_username": "orpheus",
    "name": "Orpheus", "picture": "https://…", "email": "orpheus@hackclub.com" }
  ```

  `sub` is the Hindsight user id: stable, even when they change their username.

## Disconnecting

People see the apps they allowed under **Settings → Connections → Connected apps**, with
the scopes and when each was last used. **Disconnect** stops every token the app holds for
them; next time, they're asked again.
