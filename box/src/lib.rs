//! Zrzur Café box: one program on one PC of the café. Players on the café's
//! network find it, sign in, chat and talk in rooms; the owner runs it from
//! the owner screen on the same PC. Nothing here needs the internet.

pub mod bridge;
pub mod db;
pub mod discover;
pub mod hub;
pub mod owner;
pub mod voice;
pub mod zrzur;

use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use hub::Hub;
use std::time::Duration;
use tokio::sync::mpsc;
use zrzur_cafe_proto::{ToBox, ToPlayer};

/// A player's frame may not be larger than this (a message is at most 2000 letters)
const FRAME_MAX: usize = 16 * 1024;

pub fn player_routes(hub: Hub) -> Router {
    Router::new().route("/ws", get(ws)).with_state(hub)
}

async fn ws(upgrade: WebSocketUpgrade, State(hub): State<Hub>) -> impl IntoResponse {
    upgrade.max_message_size(FRAME_MAX).max_frame_size(FRAME_MAX).on_upgrade(move |socket| player(socket, hub))
}

async fn player(socket: WebSocket, hub: Hub) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<ToPlayer>();
    let id = hub.connect(tx).await;
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            let Ok(text) = serde_json::to_string(&m) else { continue };
            if sink.send(WsMessage::Text(text.into())).await.is_err() {
                break;
            }
        }
    });
    // a player that says nothing for a minute is gone (the app pings every 20 s)
    while let Ok(Some(Ok(frame))) = tokio::time::timeout(Duration::from_secs(60), stream.next()).await {
        match frame {
            WsMessage::Text(text) => match serde_json::from_str::<ToBox>(&text) {
                Ok(msg) => hub.handle(id, msg).await,
                Err(e) => log::debug!("player {id}: bad message: {e}"),
            },
            WsMessage::Close(_) => break,
            _ => {}
        }
    }
    hub.disconnect(id).await;
    writer.abort();
}
