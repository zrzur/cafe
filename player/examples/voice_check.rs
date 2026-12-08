//! Voice through a running café box, with no window and no microphone:
//! two players make accounts, join the same room's voice; one sends a
//! 440 Hz tone, the other must hear it.
//!
//! `cargo run -p zrzur-cafe-player --example voice_check -- [box address]`

use futures_util::{SinkExt, StreamExt};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as Ws;
use zrzur_cafe_proto::{ToBox, ToPlayer, PROTOCOL};

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn say(ws: &mut Socket, m: ToBox) {
    ws.send(Ws::Text(serde_json::to_string(&m).unwrap().into())).await.unwrap();
}

async fn wait_for<T>(ws: &mut Socket, mut f: impl FnMut(ToPlayer) -> Option<T>) -> T {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), ws.next()).await.expect("the box answers").unwrap().unwrap();
        if let Ws::Text(t) = frame {
            let m: ToPlayer = serde_json::from_str(&t).unwrap();
            if let ToPlayer::Problem { problem } = &m {
                panic!("the box said: {problem:?}");
            }
            if let Some(x) = f(m) {
                return x;
            }
        }
    }
}

/// A player: account, then a voice token for the first room
async fn player(addr: &str, name: &str) -> (Socket, String, u16, i64) {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await.expect("box reachable");
    say(&mut ws, ToBox::Hello { protocol: PROTOCOL, pc: format!("TEST-{name}") }).await;
    wait_for(&mut ws, |m| matches!(m, ToPlayer::Cafe { .. }).then_some(())).await;
    say(&mut ws, ToBox::Register { name: name.into(), pin: "1234".into() }).await;
    let room = wait_for(&mut ws, |m| if let ToPlayer::Rooms { rooms } = m { rooms.first().map(|r| r.id) } else { None }).await;
    say(&mut ws, ToBox::JoinVoice { room }).await;
    let (port, token) = wait_for(&mut ws, |m| if let ToPlayer::Voice { port, token, .. } = m { Some((port, token)) } else { None }).await;
    (ws, token, port, room)
}

#[tokio::main]
async fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:47801".into());
    let host = addr.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() % 100000;

    let (_wa, token_a, port, room) = player(&addr, &format!("Bot A{stamp}")).await;
    let (_wb, token_b, _, _) = player(&addr, &format!("Bot B{stamp}")).await;
    let url = format!("ws://{host}:{port}");
    println!("both players have voice tokens for room {room}; voice server {url}");

    let mut opts = RoomOptions::default();
    opts.auto_subscribe = true;
    let (a, _) = Room::connect(&url, &token_a, opts.clone()).await.expect("A joins voice");
    let (b, mut b_events) = Room::connect(&url, &token_b, opts).await.expect("B joins voice");
    println!("both are in the voice room");

    // A sends a tone
    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
    let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    a.local_participant()
        .publish_track(LocalTrack::Audio(track), TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() })
        .await
        .expect("A publishes");
    tokio::spawn(async move {
        let mut t = 0usize;
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        loop {
            tick.tick().await;
            let data: Vec<i16> = (0..480).map(|i| ((((t + i) as f32) * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 8000.0) as i16).collect();
            t += 480;
            let frame = AudioFrame { data: data.into(), sample_rate: 48_000, num_channels: 1, samples_per_channel: 480 };
            let _ = source.capture_frame(&frame).await;
        }
    });

    // B listens for it
    let heard = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(e) = b_events.recv().await {
            if let RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(t), .. } = e {
                let mut stream = NativeAudioStream::new(t.rtc_track(), 48_000, 1);
                let mut loud = 0;
                while let Some(frame) = stream.next().await {
                    let rms = (frame.data.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / frame.data.len().max(1) as f64).sqrt();
                    if rms > 1000.0 {
                        loud += 1;
                        if loud >= 50 {
                            return rms;
                        }
                    }
                }
            }
        }
        0.0
    })
    .await;
    match heard {
        Ok(rms) if rms > 0.0 => println!("PASS: B hears A's tone through the box (level {rms:.0})"),
        _ => {
            println!("FAIL: B did not hear A");
            std::process::exit(1);
        }
    }
    let _ = a.close().await;
    let _ = b.close().await;
}
