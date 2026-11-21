//! End-to-end test against a real Postgres. Runs only when `DATABASE_URL` is set (CI and
//! `docker compose up -d` provide one); otherwise it prints a notice and passes.
//!
//! Each run creates a throwaway database, so it never touches your dev data.

use std::str::FromStr;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use chrono::{Duration, Utc};
use hindsight_server::config::Config;
use hindsight_server::state::AppState;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(b) = bearer {
        req = req.header(header::AUTHORIZATION, format!("Bearer {b}"));
    }
    let req = match body {
        Some(v) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

struct TestDb {
    admin: PgConnectOptions,
    name: String,
    pool: PgPool,
    url: String,
}

impl TestDb {
    async fn create(base_url: &str) -> TestDb {
        let base = PgConnectOptions::from_str(base_url).expect("valid DATABASE_URL");
        let admin = base.clone().database("postgres");
        let name = format!("hindsight_test_{}", Uuid::new_v4().simple());
        let mut conn = admin.connect().await.expect("connect to postgres");
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&mut conn)
            .await
            .expect("create test database");
        let opts = base.database(&name);
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect_with(opts.clone())
            .await
            .expect("connect to test database");
        let url = base_url
            .rsplit_once('/')
            .map(|(head, _)| format!("{head}/{name}"))
            .unwrap_or_else(|| base_url.to_string());
        TestDb {
            admin,
            name,
            pool,
            url,
        }
    }

    async fn drop(self) {
        self.pool.close().await;
        if let Ok(mut conn) = self.admin.connect().await {
            let _ = sqlx::query(&format!(
                "DROP DATABASE IF EXISTS {} WITH (FORCE)",
                self.name
            ))
            .execute(&mut conn)
            .await;
        }
    }
}

fn minute_ago(mins: i64) -> i64 {
    let t = (Utc::now() - Duration::minutes(mins)).timestamp();
    t - t % 60
}

#[tokio::test]
async fn migrations_device_flow_sync_and_stats() {
    let Ok(base_url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set; skipping Postgres integration test");
        return;
    };
    let db = TestDb::create(&base_url).await;

    // --- migrations (and idempotence of the startup partition step) -------------------
    hindsight_server::prepare_database(&db.pool)
        .await
        .expect("migrations");
    hindsight_server::prepare_database(&db.pool)
        .await
        .expect("migrations are re-runnable");
    let (tables,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM information_schema.tables
         WHERE table_schema = 'public' AND table_name IN
         ('users','devices','projects','minute_buckets','chain_heads','submissions','evidence')",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(tables, 7);
    let (parts,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM pg_inherits WHERE inhparent = 'minute_buckets'::regclass",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(
        parts >= 2,
        "current and next month partitions exist, got {parts}"
    );

    let state = AppState::new(db.pool.clone(), Config::for_tests(db.url.clone())).unwrap();
    let app = hindsight_server::router(state);

    // --- health -----------------------------------------------------------------------
    let (st, body) = call(&app, "GET", "/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["status"], "ok");

    // --- a user (normally created by the Hack Club Auth callback) ------------------------
    let (user_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO users (hca_id, username, slack_id, verification_status)
         VALUES ('ident!test', 'orpheus', 'U123', 'verified') RETURNING id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();

    // --- device-code flow ------------------------------------------------------------------
    let (st, code) = call(
        &app,
        "POST",
        "/device/code",
        None,
        Some(json!({"device_name": "test laptop", "platform": "linux"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let device_code = code["device_code"].as_str().unwrap().to_string();
    let user_code = code["user_code"].as_str().unwrap().to_string();
    assert_eq!(code["interval"], 5);

    let (st, body) = call(
        &app,
        "POST",
        "/device/token",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "authorization_pending");

    // Polling again immediately is rate limited.
    let (_, body) = call(
        &app,
        "POST",
        "/device/token",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(body["error"], "slow_down");

    // The human approves in the browser (simulated).
    sqlx::query("UPDATE device_codes SET status = 'approved', user_id = $1, last_polled_at = NULL WHERE user_code = $2")
        .bind(user_id)
        .bind(&user_code)
        .execute(&db.pool)
        .await
        .unwrap();

    let (st, tok) = call(
        &app,
        "POST",
        "/device/token",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{tok}");
    let api_key = tok["api_key"].as_str().unwrap().to_string();
    assert!(api_key.starts_with("hsd_"));
    assert_eq!(tok["username"], "orpheus");

    // The key is shown once and stored hashed.
    let (stored,): (i64,) = sqlx::query_as("SELECT count(*) FROM devices WHERE api_key_hash = $1")
        .bind(blake3::hash(api_key.as_bytes()).as_bytes().to_vec())
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(stored, 1);
    sqlx::query("UPDATE device_codes SET last_polled_at = NULL")
        .execute(&db.pool)
        .await
        .unwrap();
    let (st, body) = call(
        &app,
        "POST",
        "/device/token",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"], "expired_token",
        "a code can only be redeemed once"
    );

    // --- sync ------------------------------------------------------------------------------
    let (m1, m2) = (minute_ago(10), minute_ago(9));
    let head =
        |hash: &str| json!({"seq": 1, "hash": hash, "event_count": 5, "last_event_ts": null});
    let good_hash = "a".repeat(64);
    let sync_body = |h1: u32, a1: u32| {
        json!({
            "schema_version": 1,
            "buckets": [
                {"minute": m1, "project": "hindsight", "human_s": h1, "ai_s": a1, "checkins": 1},
                {"minute": m2, "project": null, "human_s": 10, "ai_s": 0, "checkins": 0}
            ],
            "chain_head": head(&good_hash)
        })
    };

    let (st, _) = call(&app, "POST", "/api/v1/sync", None, Some(sync_body(30, 30))).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _) = call(
        &app,
        "POST",
        "/api/v1/sync",
        Some("hsd_wrong"),
        Some(sync_body(30, 30)),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, resp) = call(
        &app,
        "POST",
        "/api/v1/sync",
        Some(&api_key),
        Some(sync_body(30, 30)),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{resp}");
    assert_eq!(resp["accepted_buckets"], 2);
    assert!(resp["received_at"].is_string());

    // Idempotent, and a smaller re-send never lowers credited time.
    let (st, _) = call(
        &app,
        "POST",
        "/api/v1/sync",
        Some(&api_key),
        Some(sync_body(5, 5)),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (rows,): (i64,) = sqlx::query_as("SELECT count(*) FROM minute_buckets")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(rows, 2);
    let (heads,): (i64,) = sqlx::query_as("SELECT count(*) FROM chain_heads")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(heads, 1);

    // A head that contradicts a recorded one is rejected.
    let mut forked = sync_body(30, 30);
    forked["chain_head"] = head(&"b".repeat(64));
    let (st, _) = call(&app, "POST", "/api/v1/sync", Some(&api_key), Some(forked)).await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Invalid data is rejected.
    let bad = json!({"schema_version": 1, "buckets": [
        {"minute": m1 + 1, "project": "x", "human_s": 1, "ai_s": 1, "checkins": 0}]});
    let (st, _) = call(&app, "POST", "/api/v1/sync", Some(&api_key), Some(bad)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // A bucket from two months ago creates its partition on demand.
    let old = {
        let t = (Utc::now() - Duration::days(70)).timestamp();
        t - t % 60
    };
    let old_body = json!({"schema_version": 1, "buckets": [
        {"minute": old, "project": "hindsight", "human_s": 20, "ai_s": 0, "checkins": 0}]});
    let (st, resp) = call(&app, "POST", "/api/v1/sync", Some(&api_key), Some(old_body)).await;
    assert_eq!(st, StatusCode::OK, "{resp}");

    // --- stats --------------------------------------------------------------------------------
    // Private profile: indistinguishable from a missing user.
    let (st, _) = call(&app, "GET", "/api/v1/users/orpheus/stats", None, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = call(&app, "GET", "/api/v1/users/nobody/stats", None, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    sqlx::query("UPDATE users SET public_profile = true WHERE id = $1")
        .bind(user_id)
        .execute(&db.pool)
        .await
        .unwrap();
    let (st, stats) = call(&app, "GET", "/api/v1/users/Orpheus/stats", None, None).await;
    assert_eq!(st, StatusCode::OK, "{stats}");
    let d = &stats["data"];
    assert_eq!(d["username"], "orpheus");
    assert_eq!(d["human_seconds"], 40.0); // 30 (kept at max) + 10
    assert_eq!(d["ai_assisted_seconds"], 30.0);
    assert_eq!(d["total_seconds"], 70.0);
    assert_eq!(d["checkin_count"], 1);
    assert_eq!(d["status"], "ok");
    let names: Vec<&str> = d["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["hindsight", "unknown"]);

    // The 70-day-old minute is outside the default 7-day range but inside a custom one.
    let start = (Utc::now() - Duration::days(80)).format("%Y-%m-%d");
    let (st, wide) = call(
        &app,
        "GET",
        &format!("/api/v1/users/orpheus/stats?start_date={start}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wide["data"]["human_seconds"], 60.0);

    db.drop().await;
}
