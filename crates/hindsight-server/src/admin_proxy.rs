//! `/admin`, passed on to the private admin panel (Hindsight-Secrets) when `ADMIN_UPSTREAM`
//! names it, so the panel is served from this server's own address and port: no second port
//! to publish and no proxy rule of its own.
//!
//! The panel reads the website's session cookie and checks every request itself (an admin's
//! session, and a form's `Origin` against its `Host`), so this passes requests on as they came:
//! method, path and query, headers (`Host` and `Cookie` included) and body. It follows no
//! redirects, so the panel's own `Location` reaches the browser. Unset, `/admin` is a 404.

use std::sync::OnceLock;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::state::AppState;

/// Largest body passed on: the panel's forms carry a few notes and flag ids.
pub const MAX_BODY_BYTES: usize = 64 * 1024;

/// How long the panel gets to answer. Its pages are a few queries each.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Headers about one connection, not the request, which a proxy must not pass on (RFC 9110
/// section 7.6.1), and the length, which the body sets again on the way out.
fn per_connection(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "content-length"
    )
}

/// `headers` without those about the connection: the fixed list, and any `Connection` names.
fn end_to_end(headers: &HeaderMap) -> HeaderMap {
    let named: Vec<String> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|n| n.trim().to_ascii_lowercase())
        .collect();
    let mut out = HeaderMap::new();
    for (name, value) in headers {
        if !per_connection(name) && !named.iter().any(|n| n == name.as_str()) {
            out.append(name.clone(), value.clone());
        }
    }
    out
}

/// One client for every forwarded request, which never follows a redirect itself.
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .unwrap_or_default()
    })
}

/// `ANY /admin` and `/admin/*`: the panel's answer to the same request.
pub async fn forward(State(s): State<AppState>, req: Request) -> Response {
    match s.cfg.admin_upstream.as_deref() {
        Some(upstream) => pass_on(upstream, req).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Send `req` to `upstream` (`http://secrets:8090`) and return its response.
pub async fn pass_on(upstream: &str, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let Ok(body) = axum::body::to_bytes(body, MAX_BODY_BYTES).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let target = parts
        .uri
        .path_and_query()
        .map_or("/admin", |pq| pq.as_str());
    let sent = client()
        .request(parts.method, format!("{upstream}{target}"))
        .headers(end_to_end(&parts.headers))
        .body(body)
        .send()
        .await;
    let answer = match sent {
        Ok(answer) => answer,
        Err(e) => {
            tracing::warn!("admin panel unreachable: {e}");
            return (
                StatusCode::BAD_GATEWAY,
                [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                "The admin panel isn't answering.",
            )
                .into_response();
        }
    };
    let status = answer.status();
    let headers = end_to_end(answer.headers());
    let body: Bytes = match answer.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("admin panel's answer was cut off: {e}");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    let mut out = Response::new(Body::from(body));
    *out.status_mut() = status;
    *out.headers_mut() = headers;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::any;
    use axum::Router;

    /// A stand-in panel that answers with what it was sent, and a redirect.
    async fn panel() -> String {
        async fn echo(req: Request) -> Response {
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 1024).await.unwrap_or_default();
            let seen = format!(
                "{} {} host={} cookie={} origin={} conn={} body={}",
                parts.method,
                parts.uri,
                parts.headers[header::HOST].to_str().unwrap_or(""),
                parts.headers[header::COOKIE].to_str().unwrap_or(""),
                parts.headers[header::ORIGIN].to_str().unwrap_or(""),
                parts.headers.contains_key("x-hop"),
                String::from_utf8_lossy(&body),
            );
            (
                StatusCode::SEE_OTHER,
                [
                    (header::LOCATION, "/admin/users/ann#decide"),
                    (header::REFERRER_POLICY, "same-origin"),
                ],
                seen,
            )
                .into_response()
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, Router::new().fallback(any(echo))).await;
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn a_form_reaches_the_panel_as_the_browser_sent_it_and_its_redirect_comes_back() {
        let upstream = panel().await;
        let req = Request::builder()
            .method("POST")
            .uri("/admin/users/ann?back=open")
            .header(header::HOST, "hindsight.example.com")
            .header(header::COOKIE, "hs_session=abc")
            .header(header::ORIGIN, "https://hindsight.example.com")
            .header(header::CONNECTION, "x-hop")
            .header("x-hop", "1")
            .body(Body::from("status=confirmed"))
            .unwrap();
        let res = pass_on(&upstream, req).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER, "not followed here");
        assert_eq!(res.headers()[header::LOCATION], "/admin/users/ann#decide");
        assert_eq!(res.headers()[header::REFERRER_POLICY], "same-origin");
        let body = axum::body::to_bytes(res.into_body(), 4096).await.unwrap();
        assert_eq!(
            String::from_utf8_lossy(&body),
            "POST /admin/users/ann?back=open host=hindsight.example.com cookie=hs_session=abc \
             origin=https://hindsight.example.com conn=false body=status=confirmed"
        );
    }

    #[tokio::test]
    async fn a_panel_that_is_down_is_a_bad_gateway() {
        // Nothing listens on port 9 (discard) here.
        let req = Request::builder()
            .uri("/admin")
            .body(Body::empty())
            .unwrap();
        let res = pass_on("http://127.0.0.1:9", req).await;
        assert_eq!(res.status(), StatusCode::BAD_GATEWAY);
    }

    #[test]
    fn connection_headers_stay_behind() {
        assert!(per_connection(&header::CONNECTION));
        assert!(per_connection(&header::TRANSFER_ENCODING));
        assert!(!per_connection(&header::COOKIE));
        assert!(!per_connection(&header::HOST));
    }
}
