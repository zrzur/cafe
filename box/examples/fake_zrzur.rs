//! A stand-in for Zrzur, to try the café's voice bridge on one PC with no
//! internet: `cargo run -p zrzur-cafe-box --example fake_zrzur -- <livekit-server> <secs>`
//!
//! - starts a second voice server (port 7890) playing the part of Zrzur's;
//! - answers the two calls the bridge makes (`GET /` and
//!   `POST /channels/{id}/join_call`) on http://127.0.0.1:47890 for the bot
//!   token `lab-bot-token`;
//! - puts two friends abroad in the channel, each speaking their own tone
//!   (Sami 220 Hz in even seconds, Lina 330 Hz in odd seconds, 6000 peak:
//!   heard clean, about 4243 loud), and Sami says every 5 s whom he hears
//!   and how loud. The café should hear them as two people, not one mix.
//!
//! Point a test box at it (settings zrzur_api = http://127.0.0.1:47890,
//! zrzur_token = lab-bot-token, room linked with CHANNEL and its voice on).

use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use zrzur_cafe_box::voice::{jwt, Keys};

pub const CHANNEL: &str = "01LABCHANNEL00000000000000";
const BOT_TOKEN: &str = "lab-bot-token";
const PORT: u16 = 7890;

fn keys() -> Keys {
    Keys { key: "lab".into(), secret: "lab-secret-0123456789-0123456789-abcdef".into() }
}

fn token(room: &str, who: &str, name: &str) -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let k = keys();
    jwt(
        &k,
        json!({ "iss": k.key, "sub": who, "name": name, "nbf": t - 10, "exp": t + 3600,
                "video": { "room": room, "roomJoin": true, "canPublish": true, "canSubscribe": true } }),
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let bin = args.next().expect("give the livekit-server path");
    let secs: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(120);
    let dir = std::env::temp_dir().join("zrzur-fake-zrzur");
    std::fs::create_dir_all(&dir)?;
    let k = keys();
    let cfg = format!(
        "port: {PORT}\nbind_addresses:\n  - 127.0.0.1\nrtc:\n  tcp_port: 7891\n  port_range_start: 51000\n  port_range_end: 51100\n  use_external_ip: false\nroom:\n  auto_create: true\nlogging:\n  level: warn\nkeys:\n  {}: {}\n",
        k.key, k.secret
    );
    std::fs::write(dir.join("livekit.yaml"), cfg)?;
    let mut lk = tokio::process::Command::new(bin).arg("--config").arg(dir.join("livekit.yaml")).kill_on_drop(true).spawn()?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    let app = Router::new()
        .route("/", get(|| async { Json(json!({ "features": { "livekit": { "enabled": true, "nodes": [{ "name": "lab" }] } } })) }))
        .route(
            "/channels/{id}/join_call",
            post(|Path(id): Path<String>, h: HeaderMap, Json(b): Json<Value>| async move {
                if h.get("x-bot-token").and_then(|v| v.to_str().ok()) != Some(BOT_TOKEN) {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                println!("[zrzur] the café's bot joins channel {id} (node {})", b["node"]);
                Ok(Json(json!({ "token": token(&id, "cafe-bot", "Café bot"), "url": format!("ws://127.0.0.1:{PORT}") })))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:47890").await?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    println!("[zrzur] ready on http://127.0.0.1:47890, channel {CHANNEL}");

    // the friends at home
    let lina = tokio::spawn(friend("lina", "Lina (Dubai)", 330.0, 1, secs, false));
    friend("sami", "Sami (Berlin)", 220.0, 0, secs, true).await?;
    let _ = lina.await;
    let _ = lk.kill().await;
    println!("done");
    Ok(())
}

/// A friend in the channel: speaks `hz` in the seconds where n % 2 == `odd`;
/// `report`: says every 5 s whom they hear
async fn friend(id: &str, name: &str, hz: f64, odd: u64, secs: u64, report: bool) -> anyhow::Result<()> {
    let (room, mut events) = Room::connect(&format!("ws://127.0.0.1:{PORT}"), &token(CHANNEL, id, name), RoomOptions::default()).await?;
    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 200);
    let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    room.local_participant()
        .publish_track(LocalTrack::Audio(track), TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() })
        .await?;
    println!("[friend] {name} is in the channel");
    let heard: Arc<parking_lot::Mutex<HashMap<String, f64>>> = Arc::default();
    let h = heard.clone();
    let me = name.to_string();
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            if let RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(t), participant, .. } = e {
                let who = participant.name().to_string();
                println!("[friend] {me} hears a voice from {who}");
                let h = h.clone();
                tokio::spawn(async move {
                    let mut s = NativeAudioStream::new(t.rtc_track(), 48_000, 1);
                    while let Some(f) = s.next().await {
                        let rms = (f.data.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / f.data.len().max(1) as f64).sqrt();
                        let mut m = h.lock();
                        let e = m.entry(who.clone()).or_insert(0.0);
                        *e = e.max(rms);
                    }
                });
            }
        }
    });
    let start = std::time::Instant::now();
    let mut every = tokio::time::interval(Duration::from_millis(10));
    let mut n: u64 = 0;
    while start.elapsed().as_secs() < secs {
        every.tick().await;
        let on = (n / 100) % 2 == odd;
        let data: Vec<i16> = (0..480)
            .map(|i| if on { ((((n * 480 + i) as f64) * 2.0 * std::f64::consts::PI * hz / 48_000.0).sin() * 6000.0) as i16 } else { 0 })
            .collect();
        let _ = source.capture_frame(&AudioFrame { data: data.into(), sample_rate: 48_000, num_channels: 1, samples_per_channel: 480 }).await;
        n += 1;
        if report && n % 500 == 0 {
            let mut m = heard.lock();
            let line: Vec<String> = m.iter().map(|(k, v)| format!("{k} {v:.0}")).collect();
            println!("[friend] {name} hears (loudest in 5 s): {}", if line.is_empty() { "nobody".into() } else { line.join(", ") });
            m.clear();
        }
    }
    let _ = room.close().await;
    Ok(())
}
