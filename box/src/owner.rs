//! The owner screen: a page in the browser of the box's own PC
//! (`http://127.0.0.1:47802`), never reachable from the café's network.
//!
//! Its actions need the owner key that only the page itself carries (a
//! custom header, so another website open on that PC cannot send them), and
//! the request must name this PC as its host (no DNS-rebinding tricks).

use crate::hub::Hub;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use zrzur_cafe_proto::Problem;

#[derive(Clone)]
pub struct Owner {
    pub hub: Hub,
    pub key: String,
}

const PAGE: &str = include_str!("owner.html");

/// IBM Plex Sans Arabic (SIL OFL 1.1), the Zrzur app's type, from the
/// player's copy: the owner screen works with no internet too
const FONTS: [(&str, &[u8]); 6] = [
    ("arabic-400.ttf", include_bytes!("../../player/assets/fonts/plex-arabic-arabic-400.ttf")),
    ("arabic-600.ttf", include_bytes!("../../player/assets/fonts/plex-arabic-arabic-600.ttf")),
    ("arabic-700.ttf", include_bytes!("../../player/assets/fonts/plex-arabic-arabic-700.ttf")),
    ("latin-400.ttf", include_bytes!("../../player/assets/fonts/plex-arabic-latin-400.ttf")),
    ("latin-600.ttf", include_bytes!("../../player/assets/fonts/plex-arabic-latin-600.ttf")),
    ("latin-700.ttf", include_bytes!("../../player/assets/fonts/plex-arabic-latin-700.ttf")),
];

pub fn routes(owner: Owner) -> Router {
    Router::new()
        .route("/", get(page))
        .route("/fonts/{name}", get(font))
        .route("/api/state", get(state))
        .route("/api/announce", post(announce))
        .route("/api/cafe", post(rename_cafe))
        .route("/api/rooms", post(add_room))
        .route("/api/rooms/{id}", post(rename_room).delete(delete_room))
        .route("/api/users/{id}/mute", post(mute))
        .route("/api/users/{id}/kick", post(kick))
        .route("/api/users/{id}/ban", post(ban))
        .route("/api/users/{id}/pin", post(reset_pin))
        .route("/api/users/{id}", delete(delete_user))
        .route("/api/zrzur", get(zrzur_state).post(zrzur_set))
        .route("/api/rooms/{id}/link", post(link_room))
        .with_state(owner)
}

fn local_host(h: &HeaderMap) -> bool {
    let host = h.get("host").and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = host.rsplit_once(':').map(|(n, _)| n).unwrap_or(host);
    matches!(name, "127.0.0.1" | "localhost" | "[::1]")
}

fn allowed(o: &Owner, h: &HeaderMap) -> Result<(), Response> {
    if !local_host(h) {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if h.get("x-owner").and_then(|v| v.to_str().ok()) != Some(o.key.as_str()) {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    }
    Ok(())
}

async fn font(Path(name): Path<String>, h: HeaderMap) -> Response {
    if !local_host(&h) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match FONTS.iter().find(|(n, _)| *n == name) {
        Some((_, bytes)) => (
            [
                (axum::http::header::CONTENT_TYPE, "font/ttf"),
                (axum::http::header::CACHE_CONTROL, "max-age=86400"),
            ],
            *bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn page(State(o): State<Owner>, h: HeaderMap) -> Response {
    if !local_host(&h) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let html = PAGE.replace("__OWNER_KEY__", &o.key);
    (
        [("content-security-policy", "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-ancestors 'none'"), ("x-frame-options", "DENY")],
        Html(html),
    )
        .into_response()
}

async fn state(State(o): State<Owner>, h: HeaderMap) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    let voice_up = s.voice.running();
    let pcs: Vec<_> = s
        .conns
        .values()
        .map(|c| {
            json!({
                "pc": c.pc,
                "user": c.user,
                "voice": c.voice,
                "muted": c.muted,
                "deafened": c.deafened,
            })
        })
        .collect();
    let users: Vec<_> = s
        .db
        .users()
        .unwrap_or_default()
        .into_iter()
        .map(|(u, banned)| json!({ "id": u.id, "name": u.name, "banned": banned, "owner_muted": s.owner_muted.contains(&u.id) }))
        .collect();
    Json(json!({
        "cafe": s.cafe,
        "voice_up": voice_up,
        "pcs": pcs,
        "rooms": s.rooms_now(),
        "users": users,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct Announce {
    text: String,
    pc: Option<String>,
}

async fn announce(State(o): State<Owner>, h: HeaderMap, Json(a): Json<Announce>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if a.text.trim().is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let n = o.hub.0.lock().await.announce(&a.text, a.pc.as_deref().filter(|p| !p.is_empty()));
    Json(json!({ "reached": n })).into_response()
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

fn good_name(n: &str) -> bool {
    let n = n.trim();
    !n.is_empty() && n.chars().count() <= 40
}

async fn rename_cafe(State(o): State<Owner>, h: HeaderMap, Json(n): Json<Name>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if !good_name(&n.name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut s = o.hub.0.lock().await;
    s.cafe = n.name.trim().to_string();
    let _ = s.db.set_setting("cafe", &s.cafe);
    StatusCode::NO_CONTENT.into_response()
}

async fn add_room(State(o): State<Owner>, h: HeaderMap, Json(n): Json<Name>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if !good_name(&n.name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let s = o.hub.0.lock().await;
    let _ = s.db.add_room(&n.name);
    s.send_rooms();
    StatusCode::NO_CONTENT.into_response()
}

async fn rename_room(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(n): Json<Name>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if !good_name(&n.name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let s = o.hub.0.lock().await;
    let _ = s.db.rename_room(id, &n.name);
    s.send_rooms();
    StatusCode::NO_CONTENT.into_response()
}

async fn delete_room(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    // people in its voice leave it first
    let in_room: Vec<u64> = s.conns.iter().filter(|(_, c)| c.voice == Some(id)).map(|(k, _)| *k).collect();
    for k in in_room {
        if let Some(c) = s.conns.get_mut(&k) {
            c.voice = None;
        }
        s.send(k, zrzur_cafe_proto::ToPlayer::VoiceLeft);
    }
    let _ = s.db.delete_room(id);
    s.send_rooms();
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct Flag {
    on: bool,
}

async fn mute(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(f): Json<Flag>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let room = {
        let mut s = o.hub.0.lock().await;
        if f.on {
            s.owner_muted.insert(id);
        } else {
            s.owner_muted.remove(&id);
        }
        s.send_rooms();
        s.voice_room_of(id)
    };
    if let Some(room) = room {
        let s = o.hub.0.lock().await;
        if let Err(e) = s.voice.set_may_speak(room, id, !f.on).await {
            log::warn!("voice mute: {e}");
        }
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn take_out(o: &Owner, id: i64, reason: Problem) {
    let rooms = o.hub.0.lock().await.sign_out_user(id, reason);
    let s = o.hub.0.lock().await;
    for room in rooms {
        let _ = s.voice.remove(room, id).await;
    }
}

async fn kick(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    take_out(&o, id, Problem::Removed).await;
    StatusCode::NO_CONTENT.into_response()
}

async fn ban(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(f): Json<Flag>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let _ = o.hub.0.lock().await.db.set_banned(id, f.on);
    if f.on {
        take_out(&o, id, Problem::Banned).await;
    }
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct Pin {
    pin: String,
}

async fn reset_pin(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(p): Json<Pin>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let r = o.hub.0.lock().await.db.reset_pin(id, &p.pin);
    match r {
        Ok(Ok(())) => {
            take_out(&o, id, Problem::SessionOver).await;
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

async fn delete_user(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    take_out(&o, id, Problem::Removed).await;
    let _ = o.hub.0.lock().await.db.delete_user(id);
    o.hub.0.lock().await.send_rooms();
    StatusCode::NO_CONTENT.into_response()
}

// ---------- the link with a Zrzur server ----------

async fn zrzur_state(State(o): State<Owner>, h: HeaderMap) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let s = o.hub.0.lock().await;
    let token = s.db.setting("zrzur_token").ok().flatten().unwrap_or_default();
    // the token itself never leaves the box again: its last letters only
    let hint: String = if token.is_empty() { String::new() } else { format!("…{}", token.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<String>()) };
    let links: Vec<_> = s.db.links().unwrap_or_default().into_iter().map(|(room, channel)| json!({ "room": room, "channel": channel })).collect();
    let status = s.link.status.lock().clone();
    Json(json!({
        "token": hint,
        "api": s.db.setting("zrzur_api").ok().flatten().unwrap_or_default(),
        "events": s.db.setting("zrzur_events").ok().flatten().unwrap_or_default(),
        "default_api": crate::zrzur::DEFAULT_API,
        "default_events": crate::zrzur::DEFAULT_EVENTS,
        "links": links,
        "status": status,
        "waiting": s.db.outbox_len().unwrap_or(0),
        "net_today": s.db.net_today().unwrap_or(0),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ZrzurSet {
    /// None: keep the stored one; "": remove it (the link stops)
    token: Option<String>,
    api: Option<String>,
    events: Option<String>,
}

/// "" (the default), or an address of the right kind
fn good_url(u: &str, secure: &str, plain: &str) -> bool {
    let u = u.trim();
    u.is_empty()
        || (u.len() <= 200
            && !u.chars().any(char::is_whitespace)
            && (u.starts_with(secure)
                // plain only for a test server on this PC
                || u.starts_with(&format!("{plain}127.0.0.1"))
                || u.starts_with(&format!("{plain}localhost"))))
}

fn good_token(t: &str) -> bool {
    t.len() <= 128 && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Zrzur ids are ULIDs: 26 letters and digits
pub fn good_channel(c: &str) -> bool {
    c.is_empty() || (c.len() == 26 && c.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()))
}

async fn zrzur_set(State(o): State<Owner>, h: HeaderMap, Json(z): Json<ZrzurSet>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let token = z.token.as_deref().map(str::trim);
    if token.is_some_and(|t| !good_token(t))
        || z.api.as_deref().is_some_and(|u| !good_url(u, "https://", "http://"))
        || z.events.as_deref().is_some_and(|u| !good_url(u, "wss://", "ws://"))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let s = o.hub.0.lock().await;
    if let Some(t) = token {
        let _ = s.db.set_setting("zrzur_token", t);
    }
    if let Some(u) = &z.api {
        let _ = s.db.set_setting("zrzur_api", u.trim().trim_end_matches('/'));
    }
    if let Some(u) = &z.events {
        let _ = s.db.set_setting("zrzur_events", u.trim().trim_end_matches('/'));
    }
    s.link.restart.notify_one();
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct Channel {
    channel: String,
}

async fn link_room(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(c): Json<Channel>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let channel = c.channel.trim().to_ascii_uppercase();
    if !good_channel(&channel) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let s = o.hub.0.lock().await;
    if !s.db.room_exists(id).unwrap_or(false) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let _ = s.db.set_link(id, &channel);
    s.link.restart.notify_one();
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod link_tests {
    use super::*;

    #[test]
    fn link_inputs_are_checked() {
        assert!(good_channel("01HZX3J9Q0V4K2M8N6P7R5S1T0"));
        assert!(good_channel(""));
        assert!(!good_channel("01hzx3j9q0v4k2m8n6p7r5s1t0x"));
        assert!(!good_channel("../users/me"));
        assert!(good_url("https://api.zrzur.com", "https://", "http://"));
        assert!(good_url("http://127.0.0.1:9000", "https://", "http://"));
        assert!(!good_url("http://evil.example", "https://", "http://"));
        assert!(!good_url("javascript:alert(1)", "https://", "http://"));
        assert!(good_token("abc-DEF_123.x"));
        assert!(!good_token("a b"));
    }
}