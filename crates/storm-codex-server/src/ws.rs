//! WebSocket `/ws` — broadcasts the server events (`match.parsed`, backfill progress) to
//! all the clients (site, OBS overlay, Twitch extension). Source: AppState's broadcast channel.

use crate::AppState;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use std::sync::{Arc, OnceLock};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Client messages are ignored (server-to-client broadcast only), so cap incoming frames/messages
/// tightly to prevent memory DoS.
const MAX_CLIENT_MESSAGE_BYTES: usize = 4096;
/// Maximum simultaneous WebSocket connections.
const MAX_WS_CONNECTIONS: usize = 256;

fn ws_semaphore() -> &'static Arc<Semaphore> {
    static SEM: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| Arc::new(Semaphore::new(MAX_WS_CONNECTIONS)))
}

pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    let Ok(permit) = Arc::clone(ws_semaphore()).try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_message_size(MAX_CLIENT_MESSAGE_BYTES)
        .max_frame_size(MAX_CLIENT_MESSAGE_BYTES)
        .on_upgrade(move |socket| handle(socket, state, permit))
}

async fn handle(mut socket: WebSocket, state: AppState, _permit: OwnedSemaphorePermit) {
    let mut rx = state.events.subscribe();
    loop {
        tokio::select! {
            // server event → client
            ev = rx.recv() => match ev {
                Ok(value) => {
                    let txt = value.to_string();
                    if socket.send(Message::Text(txt.into())).await.is_err() {
                        break; // client left
                    }
                }
                // lagged behind on the channel: we continue (the events are not critical)
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            },
            // client message (ping/close) — we consume nothing useful, we detect the closing
            msg = socket.recv() => match msg {
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => {}
                Some(Err(_)) => break,
            },
        }
    }
}
