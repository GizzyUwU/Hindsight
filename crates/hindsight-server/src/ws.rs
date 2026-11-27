//! `GET /ws`: WebSocket stream of live dashboard updates.
//!
//! `?username=<name>` subscribes to a user's public profile; without it the signed-in user's
//! own updates are streamed. Private profiles are only visible to their owner.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::{self, error::RecvError};
use uuid::Uuid;

use crate::auth::OptionalSession;
use crate::error::{AppError, AppResult};
use crate::state::{AppState, SyncNotice};

#[derive(Deserialize)]
pub struct WsQuery {
    username: Option<String>,
}

pub async fn ws(
    State(s): State<AppState>,
    OptionalSession(session): OptionalSession,
    Query(q): Query<WsQuery>,
    upgrade: WebSocketUpgrade,
) -> AppResult<Response> {
    let user_id = match q.username {
        Some(name) => {
            let row: Option<(Uuid, bool)> = sqlx::query_as(
                // As the stats: a held account is never public.
                "SELECT id, public_profile AND held_at IS NULL
                 FROM users WHERE lower(username) = lower($1)",
            )
            .bind(name)
            .fetch_optional(&s.pool)
            .await?;
            match row {
                Some((id, public)) if public || session == Some(id) => id,
                _ => return Err(AppError::not_found("user not found")),
            }
        }
        None => session.ok_or_else(|| AppError::unauthorized("sign in or pass ?username="))?,
    };
    let rx = s.events.subscribe();
    Ok(upgrade.on_upgrade(move |socket| pump(socket, rx, user_id)))
}

async fn pump(mut socket: WebSocket, mut rx: broadcast::Receiver<SyncNotice>, user_id: Uuid) {
    let hello = json!({ "type": "hello" }).to_string();
    if socket.send(Message::Text(hello.into())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            update = rx.recv() => match update {
                Ok(n) if n.user_id == user_id => {
                    let Ok(text) = serde_json::to_string(&n) else { continue };
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            incoming = socket.recv() => match incoming {
                None | Some(Err(_) | Ok(Message::Close(_))) => break,
                Some(Ok(_)) => {}
            },
        }
    }
}
