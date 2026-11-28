//! Hack Club Auth (OAuth 2.0 / OIDC) login, browser sessions and device API-key auth.
//!
//! Endpoints and claims come from `https://auth.hackclub.com/.well-known/openid-configuration`:
//! `/oauth/authorize`, `/oauth/token`, `/oauth/userinfo`. The stable user id is the `sub`
//! claim (e.g. `ident!abc123`); there is no username claim, so we derive one: from the Slack
//! display name people know each other by on Hack Club's Slack, else from `nickname`.

use std::collections::HashMap;
use std::convert::Infallible;

use axum::extract::{FromRef, FromRequestParts, Query, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::response::Redirect;
use axum_extra::extract::cookie::{Cookie, Key, PrivateCookieJar, SameSite};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Scopes requested from Hack Club Auth. `openid` is required to receive `sub`.
pub const SCOPES: &str = "openid profile slack_id verification_status";

const SESSION_COOKIE: &str = "hs_session";
const STATE_COOKIE: &str = "hs_oauth_state";
const RETURN_COOKIE: &str = "hs_return_to";

// ---- small helpers -------------------------------------------------------------------

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::fill(&mut buf[..]);
    hex::encode(buf)
}

/// blake3 of a secret token, as stored in the database.
pub fn hash_token(token: &str) -> Vec<u8> {
    blake3::hash(token.as_bytes()).as_bytes().to_vec()
}

fn cookie(
    name: &'static str,
    value: String,
    secure: bool,
    max_age: time::Duration,
) -> Cookie<'static> {
    Cookie::build((name, value))
        .path("/")
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .max_age(max_age)
        .build()
}

/// Only allow same-site relative redirects.
pub fn safe_return_to(s: &str) -> String {
    if s.starts_with('/') && !s.starts_with("//") && !s.contains('\\') && s.len() < 512 {
        s.to_string()
    } else {
        "/".to_string()
    }
}

const RESERVED_USERNAMES: &[&str] = &["current", "me", "admin", "api", "root", "hindsight", "byte"];

/// Lowercase `[a-z0-9_-]`: an underscore stays one, as Slack names use them (`mixid_mbb`),
/// and other separators become a dash; no repeated or edge separators, max 32 chars.
pub fn slugify(s: &str) -> String {
    let separated = |o: &String| o.ends_with('-') || o.ends_with('_');
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if c == '_' && !separated(&out) {
            out.push('_');
        } else if matches!(c, ' ' | '-' | '.') && !separated(&out) {
            out.push('-');
        }
    }
    let edge = |c: char| c == '-' || c == '_';
    out.trim_matches(edge)
        .chars()
        .take(32)
        .collect::<String>()
        .trim_matches(edge)
        .to_string()
}

/// The username to give someone: their Slack display name when cachet knows it, else their
/// Hack Club nickname or name.
pub fn base_username(slack_name: Option<&str>, info: &UserInfo) -> String {
    let base = [
        slack_name,
        info.nickname.as_deref(),
        info.name.as_deref(),
        info.given_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(slugify)
    .find(|s| s.len() >= 2)
    .unwrap_or_else(|| "hacker".to_string());
    if RESERVED_USERNAMES.contains(&base.as_str()) {
        format!("{base}-user")
    } else {
        base
    }
}

// ---- extractors ------------------------------------------------------------------------

/// The logged-in browser user, if any.
///
/// Works with any state that holds the cookie key, not only [`AppState`]: the private admin
/// panel reads the same session (with a key derived from the same `SESSION_SECRET` by
/// [`crate::state::derive_cookie_key`]) rather than parsing the cookie itself.
pub struct OptionalSession(pub Option<Uuid>);

impl<S> FromRequestParts<S> for OptionalSession
where
    S: Send + Sync,
    Key: FromRef<S>,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Infallible> {
        let jar = match PrivateCookieJar::<Key>::from_request_parts(parts, state).await {
            Ok(jar) => jar,
            Err(e) => match e {},
        };
        Ok(OptionalSession(
            jar.get(SESSION_COOKIE)
                .and_then(|c| Uuid::parse_str(c.value()).ok()),
        ))
    }
}

/// A device authenticated by `Authorization: Bearer <api key>`.
pub struct DeviceAuth {
    pub device_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
}

impl FromRequestParts<AppState> for DeviceAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AppError::unauthorized("missing API key"))?;

        let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(
            "UPDATE devices d SET last_seen_at = now()
             FROM users u
             WHERE d.api_key_hash = $1 AND d.revoked_at IS NULL AND u.id = d.user_id
             RETURNING d.id, d.user_id, u.username",
        )
        .bind(hash_token(token))
        .fetch_optional(&state.pool)
        .await?;

        let (device_id, user_id, username) =
            row.ok_or_else(|| AppError::unauthorized("invalid or revoked API key"))?;
        Ok(DeviceAuth {
            device_id,
            user_id,
            username,
        })
    }
}

/// A user reading their own data: a device by its API key, or the website's dashboard by its
/// session cookie. A bearer header, when present, wins and must be
/// valid; it never falls back to the cookie.
pub struct UserAuth {
    pub user_id: Uuid,
    /// The device asking; `None` for the website.
    pub device_id: Option<Uuid>,
}

impl FromRequestParts<AppState> for UserAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        if parts.headers.contains_key(AUTHORIZATION) {
            let device = DeviceAuth::from_request_parts(parts, state).await?;
            return Ok(UserAuth {
                user_id: device.user_id,
                device_id: Some(device.device_id),
            });
        }
        let OptionalSession(session) = match OptionalSession::from_request_parts(parts, state).await
        {
            Ok(s) => s,
            Err(e) => match e {},
        };
        let user_id = session.ok_or_else(|| AppError::unauthorized("sign in first"))?;
        // A session for a user who has since been deleted is no session.
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(user_id)
            .fetch_one(&state.pool)
            .await?;
        if !exists {
            return Err(AppError::unauthorized("sign in first"));
        }
        Ok(UserAuth {
            user_id,
            device_id: None,
        })
    }
}

/// `GET /api/v1/me`: who the website is signed in as.
pub async fn me(State(s): State<AppState>, auth: UserAuth) -> AppResult<axum::Json<Me>> {
    Ok(axum::Json(load_me(&s.pool, auth.user_id).await?))
}

/// The account behind `user_id`.
pub async fn load_me(pool: &PgPool, user_id: Uuid) -> AppResult<Me> {
    let (username, display_name, slack_id): (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT username, display_name, slack_id FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(pool)
            .await?;
    Ok(Me {
        username,
        display_name,
        slack_id,
    })
}

#[derive(Debug, serde::Serialize)]
pub struct Me {
    pub username: String,
    pub display_name: Option<String>,
    pub slack_id: Option<String>,
}

/// Hack Club's Slack profile cache, the one the app asks too: picture and name by Slack ID.
const CACHET_URL: &str = "https://cachet.dunkirk.sh";

/// Slack IDs look like `U062UG485EE`; anything else is never sent on.
fn valid_slack_id(id: &str) -> bool {
    (9..=12).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct SlackProfile {
    /// The Slack display name (falls back to the Slack real name).
    pub display_name: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachetUser {
    display_name: Option<String>,
    real_name: Option<String>,
    image_url: Option<String>,
}

/// `GET /api/v1/me/slack`: your Slack name and picture, for the website's profile, the same
/// way the app finds them. Empty when there is no Slack ID or cachet can't be reached; the
/// page then shows your username and initial.
pub async fn slack_profile(
    State(s): State<AppState>,
    auth: UserAuth,
) -> AppResult<(
    [(axum::http::HeaderName, &'static str); 1],
    axum::Json<SlackProfile>,
)> {
    let slack_id: Option<String> = sqlx::query_scalar("SELECT slack_id FROM users WHERE id = $1")
        .bind(auth.user_id)
        .fetch_one(&s.pool)
        .await?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, max-age=3600")],
        axum::Json(slack_lookup(&s, slack_id.as_deref()).await),
    ))
}

/// How long a Slack answer is kept, and how long a failed lookup waits before trying again.
const SLACK_KEEP: std::time::Duration = std::time::Duration::from_secs(3600);
const SLACK_RETRY: std::time::Duration = std::time::Duration::from_secs(600);

/// Slack names and pictures by Slack ID, with when each was looked up.
pub type SlackCache = std::sync::Mutex<HashMap<String, (std::time::Instant, SlackProfile)>>;

/// The Slack name and picture for `slack_id`, from the cache when it's fresh enough.
pub async fn slack_lookup(s: &AppState, slack_id: Option<&str>) -> SlackProfile {
    slack_lookup_in(&s.http, &s.slack, slack_id).await
}

/// [`slack_lookup`] with a client and cache of its own, for the admin panel, which shows its
/// admin the way the dashboard shows its user.
pub async fn slack_lookup_in(
    http: &reqwest::Client,
    cache: &SlackCache,
    slack_id: Option<&str>,
) -> SlackProfile {
    let Some(id) = slack_id.filter(|id| valid_slack_id(id)) else {
        return SlackProfile::default();
    };
    let cached = cache.lock().ok().and_then(|c| c.get(id).cloned());
    if let Some((at, profile)) = &cached {
        let found = profile.display_name.is_some() || profile.image_url.is_some();
        if at.elapsed() < if found { SLACK_KEEP } else { SLACK_RETRY } {
            return profile.clone();
        }
    }
    let mut profile = SlackProfile::default();
    let found = http
        .get(format!("{CACHET_URL}/users/{id}"))
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status);
    match found {
        Ok(resp) => match resp.json::<CachetUser>().await {
            Ok(u) => {
                let named = |n: Option<String>| n.filter(|n| !n.trim().is_empty());
                profile.display_name = named(u.display_name).or(named(u.real_name));
                profile.image_url = u.image_url.filter(|u| u.starts_with("https://"));
            }
            Err(e) => tracing::warn!("bad Slack profile response: {e}"),
        },
        Err(e) => {
            tracing::warn!("Slack profile lookup failed: {e}");
            // Slack being down doesn't take away the name we had.
            if let Some((_, old)) = cached {
                profile = old;
            }
        }
    }
    if let Ok(mut c) = cache.lock() {
        if c.len() > 10_000 {
            c.clear();
        }
        c.insert(id.to_string(), (std::time::Instant::now(), profile.clone()));
    }
    profile
}

/// `POST /auth/logout`: end the browser session and go back to the front page (the
/// dashboard's Sign out is a plain form). The cookie is SameSite=Lax, so another site can't
/// sign you out with a cross-site POST.
pub async fn logout(jar: PrivateCookieJar) -> (PrivateCookieJar, Redirect) {
    (
        jar.remove(Cookie::build(SESSION_COOKIE).path("/").build()),
        Redirect::to("/"),
    )
}

// ---- OAuth flow --------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct LoginQuery {
    return_to: Option<String>,
}

/// `GET /auth/login`: redirect to Hack Club Auth.
pub async fn login(
    State(s): State<AppState>,
    Query(q): Query<LoginQuery>,
    jar: PrivateCookieJar,
) -> AppResult<(PrivateCookieJar, Redirect)> {
    if !s.cfg.hca_configured() {
        return Err(AppError::unavailable(
            "Hack Club Auth is not configured (set HCA_CLIENT_ID and HCA_CLIENT_SECRET)",
        ));
    }
    let state = random_hex(16);
    let redirect_uri = s.cfg.redirect_uri();
    let url = reqwest::Url::parse_with_params(
        &format!("{}/oauth/authorize", s.cfg.hca_base_url),
        &[
            ("client_id", s.cfg.hca_client_id.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("state", state.as_str()),
        ],
    )
    .map_err(AppError::internal)?;

    let secure = s.cfg.secure_cookies();
    let ttl = time::Duration::minutes(10);
    let jar = jar
        .add(cookie(STATE_COOKIE, state, secure, ttl))
        .add(cookie(
            RETURN_COOKIE,
            safe_return_to(q.return_to.as_deref().unwrap_or("/")),
            secure,
            ttl,
        ));
    Ok((jar, Redirect::to(url.as_str())))
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

/// Claims from `/oauth/userinfo` (scopes: openid profile slack_id verification_status).
#[derive(Debug, Deserialize)]
pub struct UserInfo {
    pub sub: String,
    pub name: Option<String>,
    pub nickname: Option<String>,
    pub given_name: Option<String>,
    pub slack_id: Option<String>,
    pub verification_status: Option<String>,
}

/// `GET /auth/callback`: exchange the code, upsert the user, start a session.
pub async fn callback(
    State(s): State<AppState>,
    Query(q): Query<CallbackQuery>,
    jar: PrivateCookieJar,
) -> AppResult<(PrivateCookieJar, Redirect)> {
    if let Some(err) = q.error {
        return Err(AppError::bad_request(format!("login failed: {err}")));
    }
    let (Some(code), Some(state)) = (q.code, q.state) else {
        return Err(AppError::bad_request("missing code or state"));
    };
    let expected = jar.get(STATE_COOKIE).map(|c| c.value().to_string());
    if expected.as_deref() != Some(state.as_str()) {
        return Err(AppError::bad_request(
            "invalid state (login expired? try again)",
        ));
    }
    let return_to = jar
        .get(RETURN_COOKIE)
        .map(|c| safe_return_to(c.value()))
        .unwrap_or_else(|| "/".to_string());

    let token: TokenResponse = s
        .http
        .post(format!("{}/oauth/token", s.cfg.hca_base_url))
        .json(&json!({
            "client_id": s.cfg.hca_client_id,
            "client_secret": s.cfg.hca_client_secret,
            "redirect_uri": s.cfg.redirect_uri(),
            "code": code,
            "grant_type": "authorization_code",
        }))
        .send()
        .await?
        .error_for_status()
        .map_err(|e| {
            tracing::warn!("token exchange rejected: {e}");
            AppError::bad_request("Hack Club Auth rejected the login code")
        })?
        .json()
        .await?;

    let info: UserInfo = s
        .http
        .get(format!("{}/oauth/userinfo", s.cfg.hca_base_url))
        .bearer_auth(&token.access_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let slack = slack_lookup(&s, info.slack_id.as_deref()).await;
    let (user_id, username) = upsert_user(&s.pool, &info, slack.display_name.as_deref()).await?;
    tracing::info!(%username, "user logged in");

    let secure = s.cfg.secure_cookies();
    let jar = jar
        .remove(Cookie::build(STATE_COOKIE).path("/").build())
        .remove(Cookie::build(RETURN_COOKIE).path("/").build())
        .add(cookie(
            SESSION_COOKIE,
            user_id.to_string(),
            secure,
            time::Duration::days(30),
        ));
    Ok((jar, Redirect::to(&return_to)))
}

/// Whether `username` is one this server made from the Hack Club Auth claims alone, before
/// usernames came from Slack: the name itself, or with the 4-hex suffix a clash adds.
fn named_from_auth(username: &str, info: &UserInfo) -> bool {
    let base = base_username(None, info);
    let stem = format!("{}-", base.chars().take(27).collect::<String>());
    username == base
        || username.strip_prefix(&stem).is_some_and(|suffix| {
            suffix.len() == 4 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Create or update the user for a Hack Club Auth identity, named after `slack_name` (their
/// Slack display name) when there is one. Returns `(id, username)`.
pub async fn upsert_user(
    pool: &PgPool,
    info: &UserInfo,
    slack_name: Option<&str>,
) -> Result<(Uuid, String), AppError> {
    let display = info.name.clone().or_else(|| info.nickname.clone());

    let existing: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE users SET slack_id = $2, display_name = $3, verification_status = $4,
                updated_at = now()
         WHERE hca_id = $1 RETURNING id, username",
    )
    .bind(&info.sub)
    .bind(&info.slack_id)
    .bind(&display)
    .bind(&info.verification_status)
    .fetch_optional(pool)
    .await?;
    if let Some((id, username)) = existing {
        // An account named before usernames came from Slack takes its Slack name once, if
        // it's free. After that the name stays put when the Slack one changes, so links to
        // the profile keep working.
        let wanted = base_username(slack_name, info);
        if slack_name.is_some() && wanted != username && named_from_auth(&username, info) {
            let renamed: Option<String> = sqlx::query_scalar(
                "UPDATE users SET username = $2, updated_at = now()
                 WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM users WHERE username = $2)
                 RETURNING username",
            )
            .bind(id)
            .bind(&wanted)
            .fetch_optional(pool)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("could not rename {username} to {wanted}: {e}");
                None
            });
            if let Some(name) = renamed {
                tracing::info!(from = %username, to = %name, "username now from Slack");
                return Ok((id, name));
            }
        }
        return Ok((id, username));
    }

    let base = base_username(slack_name, info);
    for attempt in 0..10 {
        let candidate = if attempt == 0 {
            base.clone()
        } else {
            let suffix = random_hex(2);
            format!("{}-{suffix}", base.chars().take(27).collect::<String>())
        };
        let inserted: Option<(Uuid,)> = sqlx::query_as(
            "INSERT INTO users (hca_id, slack_id, username, display_name, verification_status)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(&info.sub)
        .bind(&info.slack_id)
        .bind(&candidate)
        .bind(&display)
        .bind(&info.verification_status)
        .fetch_optional(pool)
        .await?;
        if let Some((id,)) = inserted {
            return Ok((id, candidate));
        }
        // Either the username is taken or a concurrent login created this user.
        let raced: Option<(Uuid, String)> =
            sqlx::query_as("SELECT id, username FROM users WHERE hca_id = $1")
                .bind(&info.sub)
                .fetch_optional(pool)
                .await?;
        if let Some(row) = raced {
            return Ok(row);
        }
    }
    Err(AppError::internal("could not allocate a unique username"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(nick: Option<&str>, name: Option<&str>) -> UserInfo {
        UserInfo {
            sub: "ident!x".into(),
            name: name.map(Into::into),
            nickname: nick.map(Into::into),
            given_name: None,
            slack_id: None,
            verification_status: None,
        }
    }

    #[test]
    fn slugify_cases() {
        assert_eq!(slugify("Orpheus the Dino"), "orpheus-the-dino");
        assert_eq!(slugify("  --Hi__There!! "), "hi_there");
        assert_eq!(slugify("mixid_mbb"), "mixid_mbb");
        assert_eq!(slugify("_a. _b_"), "a-b");
        assert_eq!(slugify("ÅÄÖ"), "");
        assert_eq!(slugify(&"a".repeat(100)).len(), 32);
    }

    #[test]
    fn username_prefers_slack_name_then_nickname_then_name() {
        let zed = info(Some("Zed"), Some("Zachary"));
        assert_eq!(base_username(Some("zed_codes"), &zed), "zed_codes");
        assert_eq!(
            base_username(Some("?"), &zed),
            "zed",
            "an unusable Slack name is skipped"
        );
        assert_eq!(base_username(None, &zed), "zed");
        assert_eq!(
            base_username(None, &info(None, Some("Zachary Q"))),
            "zachary-q"
        );
        assert_eq!(base_username(None, &info(Some("x"), None)), "hacker");
        assert_eq!(base_username(None, &info(None, None)), "hacker");
    }

    #[test]
    fn reserved_usernames_are_avoided() {
        assert_eq!(
            base_username(None, &info(Some("current"), None)),
            "current-user"
        );
        assert_eq!(
            base_username(Some("Admin"), &info(None, None)),
            "admin-user"
        );
    }

    #[test]
    fn only_names_made_from_auth_are_moved_to_slack_names() {
        let maks = info(Some("Maksymilian"), Some("Maksymilian Bytom"));
        assert!(named_from_auth("maksymilian", &maks));
        assert!(
            named_from_auth("maksymilian-3fa0", &maks),
            "with a clash's suffix"
        );
        assert!(
            !named_from_auth("mixid_mbb", &maks),
            "already from Slack: stays put"
        );
        assert!(!named_from_auth("maksymilian-bytom", &maks));
        assert!(!named_from_auth("maksymilian-xyz9", &maks));
    }

    #[test]
    fn return_to_is_same_site_only() {
        assert_eq!(
            safe_return_to("/device?user_code=ABCD-EFGH"),
            "/device?user_code=ABCD-EFGH"
        );
        assert_eq!(safe_return_to("//evil.com"), "/");
        assert_eq!(safe_return_to("https://evil.com"), "/");
        assert_eq!(safe_return_to("/\\evil"), "/");
    }

    #[test]
    fn tokens_are_random_and_hashed() {
        assert_ne!(random_hex(16), random_hex(16));
        assert_eq!(random_hex(16).len(), 32);
        assert_eq!(hash_token("a"), hash_token("a"));
        assert_ne!(hash_token("a"), hash_token("b"));
        assert_eq!(hash_token("a").len(), 32);
    }
}
