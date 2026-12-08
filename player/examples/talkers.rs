//! Talking test players for a running café box, no window and no microphone:
//! a few bots sign in (or make their account), join a room's voice and take
//! turns "speaking" (a voice-like sound: a buzz with syllables), so the real
//! players' windows show who speaks, and the room's sound can be heard. Each
//! bot also reports how loud it hears everyone else (so a real player's mic
//! is checked too). The second bot mutes itself for a while.
//!
//! `cargo run -p zrzur-cafe-player --example talkers -- [box address] [room number from 1] [seconds] [bots]`
//! (`TALKERS_CHAT="hi|hello"`: each bot also writes its line in the room's chat)

use futures_util::{SinkExt, StreamExt};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message as Ws;
use zrzur_cafe_proto::{Problem, ToBox, ToPlayer, PROTOCOL};

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const NAMES: [&str; 4] = ["Talker Rami", "Talker Noor", "Talker Yara", "Talker Omar"];
/// Each bot speaks this long, then the next one
const TURN: Duration = Duration::from_millis(2500);

async fn say(ws: &mut Socket, m: ToBox) {
    ws.send(Ws::Text(serde_json::to_string(&m).unwrap().into())).await.unwrap();
}

async fn next(ws: &mut Socket) -> ToPlayer {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), ws.next()).await.expect("the box answers").unwrap().unwrap();
        if let Ws::Text(t) = frame {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

/// Signed in, in the room's voice: the socket and the voice server's address and token
async fn enter(addr: &str, n: usize, room_no: usize) -> (Socket, String, String) {
    let name = NAMES[n];
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await.expect("box reachable");
    say(&mut ws, ToBox::Hello { protocol: PROTOCOL, pc: format!("PC-{:02}", 11 + n) }).await;
    while !matches!(next(&mut ws).await, ToPlayer::Cafe { .. }) {}
    say(&mut ws, ToBox::SignIn { name: name.into(), pin: "2468".into() }).await;
    let room = loop {
        match next(&mut ws).await {
            ToPlayer::Problem { problem: Problem::WrongNameOrPin } => say(&mut ws, ToBox::Register { name: name.into(), pin: "2468".into() }).await,
            ToPlayer::Problem { problem } => panic!("{name}: the box said {problem:?}"),
            ToPlayer::Rooms { rooms } => break rooms.get(room_no.saturating_sub(1)).or(rooms.first()).expect("a room").id,
            _ => {}
        }
    };
    say(&mut ws, ToBox::JoinVoice { room }).await;
    let (port, token) = loop {
        match next(&mut ws).await {
            ToPlayer::Voice { port, token, .. } => break (port, token),
            ToPlayer::Problem { problem } => panic!("{name}: the box said {problem:?}"),
            _ => {}
        }
    };
    // TALKERS_CHAT="line of bot 1|line of bot 2|…": each bot writes its line in the room's chat
    if let Some(text) = std::env::var("TALKERS_CHAT").ok().and_then(|c| c.split('|').nth(n).map(str::to_string)) {
        tokio::time::sleep(Duration::from_millis(400 * n as u64)).await;
        say(&mut ws, ToBox::Say { room, text }).await;
    }
    let host = addr.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap();
    (ws, format!("ws://{host}:{port}"), token)
}

/// 10 ms of a voice-like sound: a 140 Hz buzz with its harmonics, opened and
/// closed four times a second like syllables
fn voice(t: usize, pitch: f32) -> Vec<i16> {
    (0..480)
        .map(|i| {
            let s = (t + i) as f32 / 48_000.0;
            let syllable = (0.5 - 0.5 * (s * 4.0 * std::f32::consts::TAU).cos()).powf(1.5);
            let buzz: f32 = (1..=6).map(|h| (s * pitch * h as f32 * std::f32::consts::TAU).sin() / h as f32).sum();
            (buzz * syllable * 5000.0) as i16
        })
        .collect()
}

#[tokio::main]
async fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut a = std::env::args().skip(1);
    let addr = a.next().unwrap_or_else(|| "127.0.0.1:47801".into());
    let room_no: usize = a.next().and_then(|x| x.parse().ok()).unwrap_or(1);
    let seconds: u64 = a.next().and_then(|x| x.parse().ok()).unwrap_or(60);
    let bots: usize = a.next().and_then(|x| x.parse().ok()).unwrap_or(2).clamp(1, NAMES.len());
    let start = Instant::now();
    let end = start + Duration::from_secs(seconds);
    let mut tasks = vec![];
    for n in 0..bots {
        let addr = addr.clone();
        tasks.push(tokio::spawn(async move {
            let (mut ws, url, token) = enter(&addr, n, room_no).await;
            let mut opts = RoomOptions::default();
            opts.auto_subscribe = true;
            let (room, mut events) = Room::connect(&url, &token, opts).await.expect("joins voice");
            println!("{} is in the voice room", NAMES[n]);
            let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
            let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
            room.local_participant()
                .publish_track(LocalTrack::Audio(track), TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() })
                .await
                .expect("publishes");
            // what this bot hears, per speaker
            let heard: Arc<parking_lot::Mutex<std::collections::HashMap<String, f64>>> = Arc::default();
            let h = heard.clone();
            tokio::spawn(async move {
                while let Some(e) = events.recv().await {
                    if let RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(t), participant, .. } = e {
                        let who = if participant.name().is_empty() { participant.identity().as_str().to_string() } else { participant.name() };
                        let h = h.clone();
                        tokio::spawn(async move {
                            let mut stream = NativeAudioStream::new(t.rtc_track(), 48_000, 1);
                            while let Some(f) = stream.next().await {
                                let rms = (f.data.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / f.data.len().max(1) as f64).sqrt();
                                let mut h = h.lock();
                                let e = h.entry(who.clone()).or_insert(0.0);
                                *e = e.max(rms);
                            }
                        });
                    }
                }
            });
            let pitch = [140.0, 210.0, 120.0, 180.0][n];
            let mut t = 0usize;
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            let mut report = Instant::now();
            let mut muted = false;
            while Instant::now() < end {
                tick.tick().await;
                let since = start.elapsed();
                let turn = (since.as_millis() / TURN.as_millis()) as usize % bots;
                // the second bot is muted from 20 s to 35 s
                let want_mute = n == 1 && (20..35).contains(&since.as_secs());
                if want_mute != muted {
                    muted = want_mute;
                    say(&mut ws, ToBox::VoiceState { muted, deafened: false }).await;
                    println!("{} {}", NAMES[n], if muted { "muted" } else { "unmuted" });
                }
                let data = if turn == n && !muted { voice(t, pitch) } else { vec![0; 480] };
                t += 480;
                let frame = AudioFrame { data: data.into(), sample_rate: 48_000, num_channels: 1, samples_per_channel: 480 };
                let _ = source.capture_frame(&frame).await;
                if report.elapsed() > Duration::from_secs(5) {
                    report = Instant::now();
                    // stay signed in, as the app does
                    say(&mut ws, ToBox::Ping).await;
                    let mut h = heard.lock();
                    let mut line: Vec<String> = h.iter().map(|(k, v)| format!("{k} {v:.0}")).collect();
                    line.sort();
                    println!("{} hears (loudest in 5 s): {}", NAMES[n], if line.is_empty() { "nobody".into() } else { line.join(", ") });
                    h.clear();
                }
            }
            let _ = room.close().await;
            say(&mut ws, ToBox::LeaveVoice).await;
        }));
    }
    for t in tasks {
        let _ = t.await;
    }
    println!("done");
}
