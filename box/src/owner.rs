//! The owner screen: a page in the browser of the box's own PC
//! (`http://127.0.0.1:47802`) and, only if the owner turns it on and sets a
//! password, of his other devices on the café's network (a box on a Linux
//! server with no screen, the owner's phone at the counter).
//!
//! Its actions need the owner key that only the page itself carries (a
//! custom header, so another website open on that PC cannot send them). On
//! the box's own PC the request must name this PC as its host (no
//! DNS-rebinding tricks); from another device it must carry a session from
//! the password sign-in (five wrong passwords: a five-minute wait).

use crate::hub::Hub;
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use zrzur_cafe_proto::Problem;

#[derive(Clone)]
pub struct Owner {
    pub hub: Hub,
    pub key: String,
    pub door: Door,
}

impl Owner {
    pub fn new(hub: Hub, key: String) -> Owner {
        Owner { hub, key, door: Door::default() }
    }

    /// Is the screen open to the café's network (turned on, with a password)?
    pub async fn lan(&self) -> bool {
        let s = self.hub.0.lock().await;
        lan_on(&s.db)
    }
}

pub fn lan_on(db: &crate::db::Db) -> bool {
    db.setting("owner_lan").ok().flatten().as_deref() == Some("1") && db.setting("owner_password").ok().flatten().is_some_and(|p| !p.is_empty())
}

/// Sign-ins from the owner's other devices
#[derive(Clone, Default)]
pub struct Door {
    /// session → last used
    sessions: Arc<Mutex<HashMap<String, Instant>>>,
    /// wrong passwords per device: how many, since when
    fails: Arc<Mutex<HashMap<IpAddr, (u32, Instant)>>>,
    /// the owner turned the network door on or off: listen again
    pub rebind: Arc<Notify>,
}

/// A session not used for this long ends
const SESSION_IDLE: Duration = Duration::from_secs(30 * 24 * 3600);
const MAX_FAILS: u32 = 5;
const FAIL_WAIT: Duration = Duration::from_secs(300);
pub const PASSWORD_MIN: usize = 8;
const COOKIE: &str = "zrzur_cafe_owner";

impl Door {
    fn session_ok(&self, h: &HeaderMap) -> bool {
        let Some(token) = cookie(h, COOKIE) else { return false };
        let mut s = self.sessions.lock();
        s.retain(|_, used| used.elapsed() < SESSION_IDLE);
        match s.get_mut(&token) {
            Some(used) => {
                *used = Instant::now();
                true
            }
            None => false,
        }
    }

    fn waiting(&self, ip: IpAddr) -> bool {
        let mut f = self.fails.lock();
        f.retain(|_, (_, since)| since.elapsed() < FAIL_WAIT);
        f.get(&ip).is_some_and(|(n, _)| *n >= MAX_FAILS)
    }

    fn failed(&self, ip: IpAddr) {
        let mut f = self.fails.lock();
        let e = f.entry(ip).or_insert((0, Instant::now()));
        e.0 += 1;
        e.1 = Instant::now();
    }

    pub fn sign_out_all(&self) {
        self.sessions.lock().clear();
    }
}

fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all("cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

fn is_local(peer: SocketAddr, h: &HeaderMap) -> bool {
    peer.ip().is_loopback() && local_host(h)
}

/// Every request passes here first: the box's own PC, or a signed-in device
async fn guard(State(o): State<Owner>, ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    if is_local(peer, req.headers()) {
        return next.run(req).await;
    }
    if peer.ip().is_loopback() || !o.lan().await {
        return (StatusCode::FORBIDDEN, Html(CLOSED)).into_response();
    }
    let path = req.uri().path();
    if path == "/login" || path.starts_with("/fonts/") || o.door.session_ok(req.headers()) {
        return next.run(req).await;
    }
    if path == "/" && req.method() == Method::GET {
        return no_frames(Html(LOGIN.to_string()));
    }
    StatusCode::UNAUTHORIZED.into_response()
}

const PAGE: &str = include_str!("owner.html");
const LOGIN: &str = include_str!("owner_login.html");
const CLOSED: &str = "<!doctype html><meta charset=utf-8><title>Zrzur Café</title><body style=\"font:16px system-ui;background:#111214;color:#ddd;padding:40px\"><p>This screen opens on the box's own PC only. The owner can open it to the café's network in Settings.</p><p dir=rtl>هذه اللوحة تُفتح على جهاز الصندوق فقط. يستطيع صاحب المقهى فتحها لشبكة المقهى من الإعدادات.</p>";

fn no_frames(body: Html<String>) -> Response {
    (
        [("content-security-policy", "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-ancestors 'none'"), ("x-frame-options", "DENY")],
        body,
    )
        .into_response()
}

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
        .route("/api/settings", post(set_settings))
        .route("/api/rooms", post(add_room))
        .route("/api/rooms/{id}", post(rename_room).delete(delete_room))
        .route("/api/users/{id}/mute", post(mute))
        .route("/api/users/{id}/kick", post(kick))
        .route("/api/users/{id}/ban", post(ban))
        .route("/api/users/{id}/pin", post(reset_pin))
        .route("/api/users/{id}", delete(delete_user))
        .route("/api/zrzur", get(zrzur_state).post(zrzur_set))
        .route("/api/rooms/{id}/link", post(link_room))
        .route("/api/rooms/{id}/voice-link", post(voice_link))
        .route("/api/rooms/{id}/messages", get(room_messages).delete(clear_room))
        .route("/api/messages/{id}", delete(delete_message))
        .route("/api/access", post(set_access))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .layer(axum::middleware::from_fn_with_state(owner.clone(), guard))
        .with_state(owner)
}

fn local_host(h: &HeaderMap) -> bool {
    let host = h.get("host").and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = host.rsplit_once(':').map(|(n, _)| n).unwrap_or(host);
    matches!(name, "127.0.0.1" | "localhost" | "[::1]")
}

/// (the guard already let only the box's PC or a signed-in device through)
fn allowed(o: &Owner, h: &HeaderMap) -> Result<(), Response> {
    if h.get("x-owner").and_then(|v| v.to_str().ok()) != Some(o.key.as_str()) {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    }
    Ok(())
}

async fn font(Path(name): Path<String>) -> Response {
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

async fn page(State(o): State<Owner>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap) -> Response {
    let here = if is_local(peer, &h) { "local" } else { "lan" };
    no_frames(Html(PAGE.replace("__OWNER_KEY__", &o.key).replace("__OWNER_HERE__", here)))
}

#[derive(Deserialize)]
struct Password {
    password: String,
}

async fn login(State(o): State<Owner>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Json(p): Json<Password>) -> Response {
    let ip = peer.ip();
    if o.door.waiting(ip) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let hash = { o.hub.0.lock().await.db.setting("owner_password").ok().flatten().unwrap_or_default() };
    let ok = tokio::task::spawn_blocking(move || crate::db::password_ok(&hash, &p.password)).await.unwrap_or(false);
    if !ok {
        o.door.failed(ip);
        o.hub.0.lock().await.log("owner_login_failed", "", &ip.to_string(), "");
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let token = crate::db::new_token();
    o.door.sessions.lock().insert(token.clone(), Instant::now());
    o.door.fails.lock().remove(&ip);
    o.hub.0.lock().await.log("owner_login", "", &ip.to_string(), "");
    (
        [("set-cookie", format!("{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}", SESSION_IDLE.as_secs()))],
        StatusCode::NO_CONTENT,
    )
        .into_response()
}

async fn logout(State(o): State<Owner>, h: HeaderMap) -> Response {
    if let Some(t) = cookie(&h, COOKIE) {
        o.door.sessions.lock().remove(&t);
    }
    ([("set-cookie", format!("{COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"))], StatusCode::NO_CONTENT).into_response()
}

#[derive(Deserialize)]
struct Access {
    lan: Option<bool>,
    password: Option<String>,
}

/// Open the screen to the café's network (or close it), set its password
async fn set_access(State(o): State<Owner>, h: HeaderMap, Json(a): Json<Access>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if let Some(p) = &a.password {
        let n = p.chars().count();
        if !(PASSWORD_MIN..=128).contains(&n) {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let p = p.clone();
        let hash = match tokio::task::spawn_blocking(move || crate::db::password_hash(&p)).await {
            Ok(Ok(h)) => h,
            _ => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
        let mut s = o.hub.0.lock().await;
        let _ = s.db.set_setting("owner_password", &hash);
        s.log("owner_password", "", "", "");
        // every other device signs in again with the new password
        o.door.sign_out_all();
    }
    let mut s = o.hub.0.lock().await;
    let before = lan_on(&s.db);
    if let Some(on) = a.lan {
        if on && s.db.setting("owner_password").ok().flatten().is_none_or(|p| p.is_empty()) {
            return StatusCode::CONFLICT.into_response();
        }
        let _ = s.db.set_setting("owner_lan", if on { "1" } else { "0" });
        if !on {
            o.door.sign_out_all();
        }
    }
    let after = lan_on(&s.db);
    if before != after {
        s.log(if after { "owner_lan_on" } else { "owner_lan_off" }, "", "", "");
        o.door.rebind.notify_one();
    }
    StatusCode::NO_CONTENT.into_response()
}

/// This box's addresses on the café's network (for "open it at …")
pub fn lan_addresses() -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = vec![];
    // asking the system which way it would go sends nothing
    for probe in ["8.8.8.8:53", "10.255.255.255:9", "192.168.255.255:9", "172.31.255.255:9"] {
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(probe).is_ok() {
                if let Ok(a) = sock.local_addr() {
                    let ip = a.ip();
                    if !ip.is_loopback() && !ip.is_unspecified() && !out.contains(&ip) {
                        out.push(ip);
                    }
                }
            }
        }
    }
    out
}

#[derive(Deserialize)]
struct Since {
    /// the owner's local midnight (unix seconds), for "today"
    today: Option<i64>,
}

async fn state(State(o): State<Owner>, h: HeaderMap, Query(q): Query<Since>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    let voice_up = s.voice.running();
    let pcs: Vec<_> = s
        .conns
        .values()
        .filter(|c| !c.pc.is_empty())
        .map(|c| {
            let owner_muted = c.user.as_ref().is_some_and(|u| s.owner_muted.contains(&u.id));
            json!({
                "pc": c.pc,
                "user": c.user,
                "since": c.since,
                "voice": c.voice,
                "muted": c.muted || owner_muted,
                "deafened": c.deafened,
                "owner_muted": owner_muted,
            })
        })
        .collect();
    let online: std::collections::HashMap<i64, String> =
        s.conns.values().filter_map(|c| c.user.as_ref().map(|u| (u.id, c.pc.clone()))).collect();
    let users: Vec<_> = s
        .db
        .accounts()
        .unwrap_or_default()
        .into_iter()
        .map(|a| {
            let muted = s.owner_muted.contains(&a.id);
            let pc = online.get(&a.id).cloned();
            json!({ "id": a.id, "name": a.name, "banned": a.banned, "owner_muted": muted, "created": a.created,
                    "last_seen": a.last_seen, "messages": a.messages, "pc": pc })
        })
        .collect();
    let counts: std::collections::HashMap<i64, i64> = s.db.message_counts().unwrap_or_default().into_iter().collect();
    let links: std::collections::HashMap<i64, String> = s.db.links().unwrap_or_default().into_iter().collect();
    let voice_links: std::collections::HashSet<i64> = s.db.voice_links().unwrap_or_default().into_iter().map(|(r, _)| r).collect();
    let rooms: Vec<_> = s
        .rooms_now()
        .into_iter()
        .map(|r| {
            json!({ "id": r.id, "name": r.name, "voice": r.voice, "messages": counts.get(&r.id).copied().unwrap_or(0),
                    "linked": links.contains_key(&r.id), "made_by": r.made_by, "locked": r.locked, "limit": r.limit,
                    "voice_linked": voice_links.contains(&r.id), "outside": r.outside, "bridge_error": s.bridge_error.get(&r.id) })
        })
        .collect();
    let today = q.today.unwrap_or_else(|| crate::hub::unix_now() - 86400);
    let in_voice = s.conns.values().filter(|c| c.user.is_some() && c.voice.is_some()).count();
    let stats = json!({
        "pcs": pcs.len(),
        "online": online.len(),
        "in_voice": in_voice,
        "messages_today": s.db.messages_since(today).unwrap_or(0),
        "accounts": users.len(),
        "net_today": s.db.net_today().unwrap_or(0),
        "link_on": s.link.status.lock().configured,
    });
    let activity: Vec<_> = s.activity.iter().rev().take(80).cloned().collect();
    let settings = json!({ "bitrate": s.bitrate(), "player_rooms": s.player_rooms() });
    let access = json!({
        "lan": lan_on(&s.db),
        "password_set": s.db.setting("owner_password").ok().flatten().is_some_and(|p| !p.is_empty()),
        "urls": lan_addresses().iter().map(|ip| format!("http://{ip}:{}", zrzur_cafe_proto::OWNER_PORT)).collect::<Vec<_>>(),
    });
    Json(json!({
        "cafe": s.cafe,
        "settings": settings,
        "access": access,
        "voice_up": voice_up,
        "pcs": pcs,
        "rooms": rooms,
        "users": users,
        "stats": stats,
        "activity": activity,
    }))
    .into_response()
}

async fn room_messages(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let s = o.hub.0.lock().await;
    Json(json!({ "messages": s.db.history(id).unwrap_or_default() })).into_response()
}

async fn delete_message(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    match s.db.delete_message(id) {
        Ok(Some(room)) => {
            s.broadcast(&zrzur_cafe_proto::ToPlayer::Deleted { room, message: id });
            s.log("deleted", "", "", "");
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn clear_room(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    if !s.db.room_exists(id).unwrap_or(false) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let _ = s.db.clear_room(id);
    s.broadcast(&zrzur_cafe_proto::ToPlayer::Cleared { room: id });
    let name = s.db.rooms().unwrap_or_default().into_iter().find(|(r, _)| *r == id).map(|(_, n)| n).unwrap_or_default();
    s.log("cleared", "", "", &name);
    StatusCode::NO_CONTENT.into_response()
}

/// The account's name, for the activity list
fn name_of(s: &crate::hub::State, id: i64) -> String {
    s.db.user(id).ok().flatten().map(|(u, _)| u.name).unwrap_or_default()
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
    let mut s = o.hub.0.lock().await;
    let pc = a.pc.as_deref().filter(|p| !p.is_empty());
    let n = s.announce(&a.text, pc);
    let text: String = a.text.trim().chars().take(120).collect();
    s.log("announce", "", pc.unwrap_or(""), &text);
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
    let name = s.cafe.clone();
    s.log("cafe_renamed", "", "", &name);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct CafeSettings {
    bitrate: Option<u32>,
    player_rooms: Option<bool>,
}

/// The voice qualities the owner may choose (bits per second)
pub const BITRATES: [u32; 3] = [64_000, 96_000, 128_000];

async fn set_settings(State(o): State<Owner>, h: HeaderMap, Json(c): Json<CafeSettings>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    if let Some(b) = c.bitrate {
        if !BITRATES.contains(&b) {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let _ = s.db.set_setting("voice_bitrate", &b.to_string());
        s.log("quality", "", "", &format!("{}", b / 1000));
    }
    if let Some(on) = c.player_rooms {
        let _ = s.db.set_setting("player_rooms", if on { "1" } else { "0" });
        s.log(if on { "rooms_on" } else { "rooms_off" }, "", "", "");
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn add_room(State(o): State<Owner>, h: HeaderMap, Json(n): Json<Name>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if !good_name(&n.name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut s = o.hub.0.lock().await;
    let _ = s.db.add_room(&n.name);
    s.send_rooms();
    s.log("room_added", "", "", n.name.trim());
    StatusCode::NO_CONTENT.into_response()
}

async fn rename_room(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(n): Json<Name>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    if !good_name(&n.name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut s = o.hub.0.lock().await;
    let old = s.room_name(id);
    let _ = s.db.rename_room(id, &n.name);
    s.send_rooms();
    s.log("room_renamed", &old, "", n.name.trim());
    StatusCode::NO_CONTENT.into_response()
}

async fn delete_room(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    // a room a player made: closed as its maker would
    if s.temp.contains_key(&id) {
        s.close_temp(id);
        return StatusCode::NO_CONTENT.into_response();
    }
    // people in its voice leave it first
    let in_room: Vec<u64> = s.conns.iter().filter(|(_, c)| c.voice == Some(id)).map(|(k, _)| *k).collect();
    for k in in_room {
        if let Some(c) = s.conns.get_mut(&k) {
            c.voice = None;
        }
        s.send(k, zrzur_cafe_proto::ToPlayer::VoiceLeft);
    }
    let old = s.room_name(id);
    let _ = s.db.delete_room(id);
    s.send_rooms();
    s.log("room_deleted", "", "", &old);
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
        let name = name_of(&s, id);
        s.log(if f.on { "muted" } else { "unmuted" }, &name, "", "");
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
    {
        let mut s = o.hub.0.lock().await;
        let name = name_of(&s, id);
        s.log("kicked", &name, "", "");
    }
    take_out(&o, id, Problem::Removed).await;
    StatusCode::NO_CONTENT.into_response()
}

async fn ban(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(f): Json<Flag>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    {
        let mut s = o.hub.0.lock().await;
        let _ = s.db.set_banned(id, f.on);
        let name = name_of(&s, id);
        s.log(if f.on { "banned" } else { "unbanned" }, &name, "", "");
    }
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
            {
                let mut s = o.hub.0.lock().await;
                let name = name_of(&s, id);
                s.log("pin", &name, "", "");
            }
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
    let name = name_of(&*o.hub.0.lock().await, id);
    take_out(&o, id, Problem::Removed).await;
    let mut s = o.hub.0.lock().await;
    let _ = s.db.delete_user(id);
    s.send_rooms();
    s.log("account_deleted", &name, "", "");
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

/// The room's voice too goes to its linked channel (a Zrzur voice channel)
async fn voice_link(State(o): State<Owner>, h: HeaderMap, Path(id): Path<i64>, Json(f): Json<Flag>) -> Response {
    if let Err(r) = allowed(&o, &h) {
        return r;
    }
    let mut s = o.hub.0.lock().await;
    if !s.db.set_link_voice(id, f.on).unwrap_or(false) {
        // link the room with a channel first
        return StatusCode::CONFLICT.into_response();
    }
    // players see the change at once (the bridge catches up within 2 s)
    if f.on {
        s.outside.entry(id).or_default();
    } else {
        s.outside.remove(&id);
    }
    s.send_rooms();
    let name = s.room_name(id);
    s.log(if f.on { "voice_linked" } else { "voice_unlinked" }, "", "", &name);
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
#[cfg(test)]
mod door_tests {
    use super::*;
    use axum::body::Body;
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::Request as Req;
    use tower::ServiceExt;

    fn owner() -> Owner {
        let keys = crate::voice::Keys { key: "k".into(), secret: "s".repeat(32) };
        Owner::new(Hub::new(crate::db::Db::memory().unwrap(), "Test café".into(), crate::voice::Server::none(keys)), "KEY".into())
    }

    async fn send(o: &Owner, from: &str, req: Req<Body>) -> Response {
        let peer: SocketAddr = from.parse().unwrap();
        routes(o.clone()).layer(MockConnectInfo(peer)).oneshot(req).await.unwrap()
    }

    fn get(path: &str, host: &str) -> Req<Body> {
        Req::get(path).header("host", host).body(Body::empty()).unwrap()
    }

    async fn text(r: Response) -> String {
        String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap()
    }

    fn login(pw: &str) -> Req<Body> {
        Req::post("/login").header("host", "192.168.1.10:47802").header("content-type", "application/json").body(Body::from(json!({ "password": pw }).to_string())).unwrap()
    }

    #[tokio::test]
    async fn the_box_pc_opens_the_screen_and_others_do_not() {
        let o = owner();
        let r = send(&o, "127.0.0.1:5000", get("/", "127.0.0.1:47802")).await;
        assert_eq!(r.status(), StatusCode::OK);
        let page = text(r).await;
        assert!(page.contains("const KEY = \"KEY\"") && page.contains("const HERE = \"local\""));
        // a web page on this PC pointing a made-up name at it (DNS rebinding)
        assert_eq!(send(&o, "127.0.0.1:5000", get("/", "evil.example:47802")).await.status(), StatusCode::FORBIDDEN);
        // a gaming PC, while the owner has not opened the screen
        assert_eq!(send(&o, "192.168.1.23:5000", get("/", "192.168.1.10:47802")).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(send(&o, "192.168.1.23:5000", login("whatever-it-is")).await.status(), StatusCode::FORBIDDEN);
        // the key is needed for every action, also on this PC
        assert_eq!(send(&o, "127.0.0.1:5000", get("/api/state", "127.0.0.1:47802")).await.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn another_device_signs_in_with_the_password() {
        let o = owner();
        // no network door without a password
        let open = |body: serde_json::Value| {
            Req::post("/api/access").header("host", "127.0.0.1:47802").header("x-owner", "KEY").header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
        };
        assert_eq!(send(&o, "127.0.0.1:5000", open(json!({ "lan": true }))).await.status(), StatusCode::CONFLICT);
        assert_eq!(send(&o, "127.0.0.1:5000", open(json!({ "password": "short" }))).await.status(), StatusCode::BAD_REQUEST);
        assert_eq!(send(&o, "127.0.0.1:5000", open(json!({ "password": "counter-2026", "lan": true }))).await.status(), StatusCode::NO_CONTENT);
        assert!(o.lan().await);
        // the phone at the counter: first the sign-in page, never the key
        let r = send(&o, "192.168.1.50:5000", get("/", "192.168.1.10:47802")).await;
        assert_eq!(r.status(), StatusCode::OK);
        let page = text(r).await;
        assert!(page.contains("/login") && !page.contains("KEY"));
        assert_eq!(send(&o, "192.168.1.50:5000", login("wrong-password")).await.status(), StatusCode::UNAUTHORIZED);
        let r = send(&o, "192.168.1.50:5000", login("counter-2026")).await;
        assert_eq!(r.status(), StatusCode::NO_CONTENT);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
        let session = set.split(';').next().unwrap().to_string();
        let with = |path: &str| Req::get(path).header("host", "192.168.1.10:47802").header("cookie", &session).body(Body::empty()).unwrap();
        let page = text(send(&o, "192.168.1.50:5000", with("/")).await).await;
        assert!(page.contains("const KEY = \"KEY\"") && page.contains("const HERE = \"lan\""));
        // a new password signs every other device out
        assert_eq!(send(&o, "127.0.0.1:5000", open(json!({ "password": "another-2026" }))).await.status(), StatusCode::NO_CONTENT);
        assert!(!text(send(&o, "192.168.1.50:5000", with("/")).await).await.contains("KEY"));
        // closing the door: other devices are turned away again
        assert_eq!(send(&o, "127.0.0.1:5000", open(json!({ "lan": false }))).await.status(), StatusCode::NO_CONTENT);
        assert_eq!(send(&o, "192.168.1.50:5000", login("another-2026")).await.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn guessing_the_password_is_slowed_down() {
        let o = owner();
        {
            let s = o.hub.0.lock().await;
            s.db.set_setting("owner_password", &crate::db::password_hash("counter-2026").unwrap()).unwrap();
            s.db.set_setting("owner_lan", "1").unwrap();
        }
        for _ in 0..MAX_FAILS {
            assert_eq!(send(&o, "192.168.1.66:5000", login("guess")).await.status(), StatusCode::UNAUTHORIZED);
        }
        // even the right one waits now, from that device
        assert_eq!(send(&o, "192.168.1.66:5000", login("counter-2026")).await.status(), StatusCode::TOO_MANY_REQUESTS);
        // another device is not held up
        assert_eq!(send(&o, "192.168.1.67:5000", login("counter-2026")).await.status(), StatusCode::NO_CONTENT);
    }
}
