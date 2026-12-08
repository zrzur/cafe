//! The link with a Zrzur server, against a fake Zrzur on this PC (its REST
//! API and its events socket, the way api.zrzur.com and events.zrzur.com
//! speak): a café message goes out under the player's name, a message
//! written on Zrzur comes into the café room, and the bot's own posts are not
//! echoed back.

use axum::extract::ws::{Message as WsMessage, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};
use zrzur_cafe_box::{db::Db, hub::Hub, voice, zrzur};
use zrzur_cafe_proto::{ToBox, ToPlayer, PROTOCOL};

const CHANNEL: &str = "01HZX3J9Q0V4K2M8N6P7R5S1T0";

#[derive(Clone, Default)]
struct Fake {
    posts: Arc<Mutex<Vec<(String, String, Value)>>>,
}

async fn post_message(State(f): State<Fake>, Path(ch): Path<String>, h: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
    let token = h.get("x-bot-token").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    f.posts.lock().await.push((ch, token, body));
    Json(json!({ "_id": "01MSG", "author": "01BOT" }))
}

async fn user(Path(id): Path<String>) -> Json<Value> {
    assert_eq!(id, "01MAHER");
    Json(json!({ "_id": id, "username": "maher", "display_name": "Maher" }))
}

async fn events(up: WebSocketUpgrade) -> axum::response::Response {
    up.on_upgrade(|mut ws| async move {
        // Authenticate first, like the real events server
        let Some(Ok(WsMessage::Text(t))) = ws.recv().await else { return };
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["type"], "Authenticate");
        if v["token"] != "test-token" {
            let _ = ws.send(WsMessage::Text(json!({ "type": "Error", "error": "InvalidSession" }).to_string().into())).await;
            return;
        }
        let _ = ws.send(WsMessage::Text(json!({ "type": "Authenticated" }).to_string().into())).await;
        let ready = json!({ "type": "Ready", "users": [{ "_id": "01BOT", "username": "cafebot", "relationship": "User" }] });
        let _ = ws.send(WsMessage::Text(ready.to_string().into())).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        // the bot's own post (must not come back), another channel, then a real one
        for m in [
            json!({ "type": "Message", "_id": "1", "channel": CHANNEL, "author": "01BOT", "content": "echo" }),
            json!({ "type": "Message", "_id": "2", "channel": "01OTHER", "author": "01MAHER", "content": "elsewhere" }),
            json!({ "type": "Message", "_id": "3", "channel": CHANNEL, "author": "01MAHER", "content": "هلا بالمقهى" }),
        ] {
            let _ = ws.send(WsMessage::Text(m.to_string().into())).await;
        }
        while let Some(Ok(_)) = ws.recv().await {}
    })
}

#[tokio::test]
async fn cafe_and_zrzur_talk_both_ways() {
    let fake = Fake::default();
    let app = Router::new()
        .route("/channels/{ch}/messages", post(post_message))
        .route("/users/{id}", get(user))
        .route("/ws", get(events))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await });

    let keys = voice::Keys { key: "k".into(), secret: "s".repeat(32) };
    let db = Db::memory().unwrap();
    db.set_setting("zrzur_token", "test-token").unwrap();
    db.set_setting("zrzur_api", &format!("http://127.0.0.1:{port}")).unwrap();
    db.set_setting("zrzur_events", &format!("ws://127.0.0.1:{port}/ws")).unwrap();
    let room = db.rooms().unwrap()[0].0;
    db.set_link(room, CHANNEL).unwrap();
    let hub = Hub::new(db, "Café Nour".into(), voice::Server::none(keys));
    let link = hub.0.lock().await.link.clone();
    tokio::spawn(zrzur::run(hub.clone(), link.clone()));

    let (tx, mut rx) = mpsc::unbounded_channel();
    let id = hub.connect(tx).await;
    hub.handle(id, ToBox::Hello { protocol: PROTOCOL, pc: "PC-03".into() }).await;
    hub.handle(id, ToBox::Register { name: "Sami".into(), pin: "1234".into() }).await;
    hub.handle(id, ToBox::Say { room, text: "GG شباب".into() }).await;

    // out: the café message reaches the channel, under the player's name
    let mut came_in = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        while let Ok(m) = rx.try_recv() {
            if let ToPlayer::Message { message } = m {
                if message.author.id < 0 {
                    came_in = Some(message);
                }
            }
        }
        if came_in.is_some() && !fake.posts.lock().await.is_empty() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "link did not work both ways in 10 s");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let posts = fake.posts.lock().await.clone();
    assert_eq!(posts.len(), 1, "sent once");
    let (ch, token, body) = &posts[0];
    assert_eq!(ch, CHANNEL);
    assert_eq!(token, "test-token");
    assert_eq!(body["content"], "GG شباب");
    assert_eq!(body["masquerade"]["name"], "Sami · Café Nour");

    // in: Maher's message is in the café room; the echo and the other channel are not
    let m = came_in.unwrap();
    assert_eq!(m.room, room);
    assert_eq!(m.text, "هلا بالمقهى");
    assert_eq!(m.author.name, "Maher · Zrzur");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let s = hub.0.lock().await;
    let history = s.db.history(room).unwrap();
    assert_eq!(history.len(), 2, "no echo: {history:?}");
    assert_eq!(s.db.outbox_len().unwrap(), 0);
    assert!(s.db.net_today().unwrap() > 0, "internet use is counted");
    assert!(link.status.lock().online);
    assert_eq!(link.status.lock().bot, "cafebot");
}

#[tokio::test]
async fn messages_wait_while_zrzur_is_away() {
    // nothing listens on this port: the message must stay in the outbox
    let keys = voice::Keys { key: "k".into(), secret: "s".repeat(32) };
    let db = Db::memory().unwrap();
    db.set_setting("zrzur_token", "test-token").unwrap();
    db.set_setting("zrzur_api", "http://127.0.0.1:9").unwrap();
    db.set_setting("zrzur_events", "ws://127.0.0.1:9/ws").unwrap();
    let room = db.rooms().unwrap()[0].0;
    db.set_link(room, CHANNEL).unwrap();
    let hub = Hub::new(db, "Café Nour".into(), voice::Server::none(keys));
    let link = hub.0.lock().await.link.clone();
    tokio::spawn(zrzur::run(hub.clone(), link.clone()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let id = hub.connect(tx).await;
    hub.handle(id, ToBox::Hello { protocol: PROTOCOL, pc: "PC-03".into() }).await;
    hub.handle(id, ToBox::Register { name: "Sami".into(), pin: "1234".into() }).await;
    hub.handle(id, ToBox::Say { room, text: "still here".into() }).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    // the café itself still works: the player got the message at once
    let mut seen = false;
    while let Ok(m) = rx.try_recv() {
        seen |= matches!(m, ToPlayer::Message { ref message } if message.text == "still here");
    }
    assert!(seen);
    assert_eq!(hub.0.lock().await.db.outbox_len().unwrap(), 1, "waits for the internet");
    assert!(!link.status.lock().online);
}
