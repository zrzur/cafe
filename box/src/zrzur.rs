//! The link with a Zrzur server (optional, needs the internet).
//!
//! The café owner adds a bot to their server on Zrzur (zrzur.com), gives it
//! "Send messages" and "Masquerade" in the channels to link, and enters its
//! token on the owner screen; then links café rooms with channels.
//!
//! - Out: a message written in a linked café room goes to its channel under
//!   the player's name ("Sami · Café Name"). Messages wait in the box's
//!   outbox while the internet is down and go out, in order, when it is back;
//!   an idempotency key per message means none is sent twice.
//! - In: a message written in a linked channel on Zrzur appears in the café
//!   room as "name · Zrzur". Messages the bot itself sent are skipped.
//! - Every byte both ways is counted, per day, for the owner screen.
//!
//! The café itself never needs this: with the link off or the internet
//! down, everything in the café works the same.

use crate::hub::Hub;
use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Message as Ws;
use zrzur_cafe_proto::ToPlayer;

pub const DEFAULT_API: &str = "https://api.zrzur.com";
pub const DEFAULT_EVENTS: &str = "wss://events.zrzur.com";

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub api: String,
    pub events: String,
    pub token: String,
}

impl Config {
    pub fn load(hub_db: &crate::db::Db) -> Option<Config> {
        let token = hub_db.setting("zrzur_token").ok().flatten().filter(|t| !t.is_empty())?;
        Some(Config {
            api: hub_db.setting("zrzur_api").ok().flatten().filter(|v| !v.is_empty()).unwrap_or_else(|| DEFAULT_API.into()),
            events: hub_db.setting("zrzur_events").ok().flatten().filter(|v| !v.is_empty()).unwrap_or_else(|| DEFAULT_EVENTS.into()),
            token,
        })
    }
}

/// How the link is doing, for the owner screen
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    pub configured: bool,
    pub online: bool,
    pub bot: String,
    pub error: String,
    pub waiting: i64,
}

#[derive(Clone)]
pub struct Link {
    pub wake: Arc<Notify>,
    pub status: Arc<parking_lot::Mutex<Status>>,
    /// A new config: both workers start over
    pub restart: Arc<Notify>,
}

impl Default for Link {
    fn default() -> Self {
        Link { wake: Arc::new(Notify::new()), status: Arc::default(), restart: Arc::new(Notify::new()) }
    }
}

async fn count(hub: &Hub, bytes: usize) {
    let _ = hub.0.lock().await.db.add_net(bytes as u64);
}

/// Run the link for as long as the box runs (restarts on a new config)
pub async fn run(hub: Hub, link: Link) {
    loop {
        let config = { Config::load(&hub.0.lock().await.db) };
        {
            let mut st = link.status.lock();
            *st = Status { configured: config.is_some(), ..Default::default() };
        }
        match config {
            None => link.restart.notified().await,
            Some(c) => {
                tokio::select! {
                    _ = sender(hub.clone(), link.clone(), c.clone()) => {}
                    _ = receiver(hub.clone(), link.clone(), c) => {}
                    _ = link.restart.notified() => {}
                }
            }
        }
    }
}

/// Send what waits in the outbox, oldest first, then wait for more
async fn sender(hub: Hub, link: Link, c: Config) {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().expect("http client");
    let mut backoff = 2u64;
    loop {
        let (batch, cafe) = {
            let s = hub.0.lock().await;
            (s.db.outbox(20).unwrap_or_default(), s.cafe.clone())
        };
        link.status.lock().waiting = batch.len() as i64;
        if batch.is_empty() {
            backoff = 2;
            tokio::select! {
                _ = link.wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            }
            continue;
        }
        let mut all_ok = true;
        for (id, channel, name, text) in batch {
            match post(&http, &c, &channel, &name, &cafe, &text, id).await {
                Ok(bytes) => {
                    count(&hub, bytes).await;
                    let _ = hub.0.lock().await.db.sent(id);
                    backoff = 2;
                }
                Err(Fail::Refused(e)) => {
                    log::warn!("zrzur refused message {id}: {e}");
                    link.status.lock().error = e;
                    let _ = hub.0.lock().await.db.failed(id);
                }
                Err(Fail::Offline(e)) => {
                    log::info!("zrzur not reachable, the message waits: {e}");
                    link.status.lock().error = e;
                    all_ok = false;
                    break;
                }
            }
        }
        if !all_ok {
            tokio::time::sleep(Duration::from_secs(backoff)).await;
            backoff = (backoff * 2).min(120);
        }
    }
}

enum Fail {
    /// Will not work by trying again (no permission, wrong channel, bad token)
    Refused(String),
    /// Try again later (no internet, the server busy)
    Offline(String),
}

/// Zrzur's masquerade name: at most 32 letters. The café's name always
/// stays on: a long player name is shortened instead, so nobody in the café
/// can pass for a member of the Zrzur server ("Maher" alone)
fn masquerade_name(name: &str, cafe: &str) -> String {
    const MAX: usize = 32;
    let name = name.trim();
    let name = if name.is_empty() { "?" } else { name };
    let cafe: String = cafe.trim().chars().take(MAX / 2).collect();
    let cafe = if cafe.is_empty() { "Café".to_string() } else { cafe };
    let room = MAX - " · ".chars().count() - cafe.chars().count();
    let short: String = if name.chars().count() > room {
        name.chars().take(room.saturating_sub(1)).collect::<String>() + "…"
    } else {
        name.to_string()
    };
    format!("{short} · {cafe}")
}

/// A player's words go to Zrzur as plain text: no mention of a member, a
/// role or everyone may ping anybody there (a zero-width space breaks them)
fn plain(text: &str) -> String {
    text.replace("<@", "<\u{200B}@")
        .replace("<%", "<\u{200B}%")
        .replace("@everyone", "@\u{200B}everyone")
        .replace("@online", "@\u{200B}online")
}

async fn post(http: &reqwest::Client, c: &Config, channel: &str, name: &str, cafe: &str, text: &str, id: i64) -> std::result::Result<usize, Fail> {
    let url = format!("{}/channels/{}/messages", c.api.trim_end_matches('/'), channel);
    let body = json!({ "content": plain(text), "masquerade": { "name": masquerade_name(name, cafe) } });
    let raw = body.to_string();
    let r = http
        .post(&url)
        .header("x-bot-token", &c.token)
        .header("content-type", "application/json")
        // the same message is never posted twice, however often it is retried
        .header("Idempotency-Key", format!("cafe-{}-{id}", &c.token.chars().take(6).collect::<String>()))
        .body(raw.clone())
        .send()
        .await
        .map_err(|e| Fail::Offline(e.to_string()))?;
    let status = r.status();
    let reply = r.bytes().await.map(|b| b.len()).unwrap_or(0);
    let used = raw.len() + reply + 400;
    if status.is_success() {
        Ok(used)
    } else if status.as_u16() == 429 || status.is_server_error() {
        Err(Fail::Offline(format!("Zrzur answered {status}")))
    } else {
        Err(Fail::Refused(format!("Zrzur answered {status}")))
    }
}

/// Listen to Zrzur's events: messages in linked channels come to the café
async fn receiver(hub: Hub, link: Link, c: Config) {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().expect("http client");
    let mut backoff = 2u64;
    loop {
        match listen(&hub, &link, &c, &http).await {
            Ok(()) => backoff = 2,
            Err(e) => {
                log::info!("zrzur events: {e:#}");
                let mut st = link.status.lock();
                st.online = false;
                st.error = format!("{e:#}");
            }
        }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(120);
    }
}

/// The events address with its path: `wss://events.zrzur.com` must ask for
/// `/?version=1…` (a bare `?…` makes the request line `GET ?…`, refused with 400)
fn events_url(base: &str) -> String {
    let base = base.trim_end_matches('/');
    let has_path = base.split_once("://").is_some_and(|(_, rest)| rest.contains('/'));
    format!("{base}{}?version=1&format=json", if has_path { "" } else { "/" })
}

async fn listen(hub: &Hub, link: &Link, c: &Config, http: &reqwest::Client) -> Result<()> {
    let url = events_url(&c.events);
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(&url)).await.context("timeout")??;
    let auth = json!({ "type": "Authenticate", "token": c.token }).to_string();
    count(hub, auth.len()).await;
    ws.send(Ws::Text(auth.into())).await?;
    let mut me = String::new();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    loop {
        tokio::select! {
            _ = ping.tick() => {
                let p = json!({ "type": "Ping", "data": 0 }).to_string();
                count(hub, p.len()).await;
                ws.send(Ws::Text(p.into())).await?;
            }
            frame = tokio::time::timeout(Duration::from_secs(70), ws.next()) => {
                let frame = frame.context("no events for 70 s")?.context("closed")??;
                let Ws::Text(text) = frame else { continue };
                count(hub, text.len()).await;
                let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                match v["type"].as_str().unwrap_or("") {
                    "Error" => anyhow::bail!("Zrzur: {}", v["error"].as_str().unwrap_or("error")),
                    "Ready" => {
                        for u in v["users"].as_array().into_iter().flatten() {
                            if let (Some(id), Some(name)) = (u["_id"].as_str(), u["username"].as_str()) {
                                let shown = u["display_name"].as_str().unwrap_or(name);
                                names.insert(id.to_string(), shown.to_string());
                                if u["relationship"].as_str() == Some("User") {
                                    me = id.to_string();
                                }
                            }
                        }
                        let mut st = link.status.lock();
                        st.online = true;
                        st.error.clear();
                        st.bot = names.get(&me).cloned().unwrap_or_default();
                    }
                    "Message" => {
                        let author = v["author"].as_str().unwrap_or("").to_string();
                        let channel = v["channel"].as_str().unwrap_or("");
                        let content = v["content"].as_str().unwrap_or("").trim().to_string();
                        // our own posts, and messages with nothing to show here
                        if author == me || content.is_empty() || v["system"].is_object() {
                            continue;
                        }
                        let room = { hub.0.lock().await.db.room_of_channel(channel).ok().flatten() };
                        let Some(room) = room else { continue };
                        let name = match v["masquerade"]["name"].as_str() {
                            Some(n) => n.to_string(),
                            None => match names.get(&author) {
                                Some(n) => n.clone(),
                                None => {
                                    let n = user_name(http, c, &author, hub).await.unwrap_or_else(|| "Zrzur".into());
                                    names.insert(author.clone(), n.clone());
                                    n
                                }
                            },
                        };
                        let text: String = content.chars().take(zrzur_cafe_proto::MESSAGE_MAX).collect();
                        let s = hub.0.lock().await;
                        if let Ok(message) = s.db.add_remote_message(room, &name, &text) {
                            s.broadcast(&ToPlayer::Message { message });
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn user_name(http: &reqwest::Client, c: &Config, id: &str, hub: &Hub) -> Option<String> {
    let r = http.get(format!("{}/users/{}", c.api.trim_end_matches('/'), id)).header("x-bot-token", &c.token).send().await.ok()?;
    let body = r.bytes().await.ok()?;
    count(hub, body.len() + 300).await;
    let v: Value = serde_json::from_slice(&body).ok()?;
    v["display_name"].as_str().or(v["username"].as_str()).map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_zrzur() {
        assert_eq!(masquerade_name("Sami", "Café Nour"), "Sami · Café Nour");
        let long = masquerade_name("Abdulrahman_Al-Khatib", "The Very Long Gaming Café Name");
        assert!(long.chars().count() <= 32, "{long}");
        assert!(long.starts_with("Abd"), "{long}");
        // the café's name is never dropped
        let pose = masquerade_name("Maher                                   x", "Nour");
        assert!(pose.ends_with(" · Nour"), "{pose}");
        assert!(pose.chars().count() <= 32, "{pose}");
        assert_eq!(masquerade_name("  ", "Nour"), "? · Nour");
    }

    #[test]
    fn words_ping_nobody() {
        let t = plain("hi <@01M96H6HXQNTQW5GW3WD7AE503> <%01ROLE> @everyone @online");
        assert!(!t.contains("<@"));
        assert!(!t.contains("<%"));
        assert!(!t.contains("@everyone"));
        assert!(!t.contains("@online"));
        assert_eq!(plain("just words"), "just words");
    }
}

#[cfg(test)]
mod url_tests {
    #[test]
    fn the_events_address_always_has_a_path() {
        assert_eq!(super::events_url("wss://events.zrzur.com"), "wss://events.zrzur.com/?version=1&format=json");
        assert_eq!(super::events_url("wss://events.zrzur.com/"), "wss://events.zrzur.com/?version=1&format=json");
        assert_eq!(super::events_url("ws://127.0.0.1:9000/ws"), "ws://127.0.0.1:9000/ws?version=1&format=json");
    }
}
