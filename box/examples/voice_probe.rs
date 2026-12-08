//! Checks a running box's voice server from the box machine itself (used by
//! the Linux package test): two listeners join café room 1's voice with the
//! box's own keys, one speaks a 440 Hz tone, the other must hear it.
//! `voice_probe <cafe.db> [ws://127.0.0.1:7880]`; prints PASS/FAIL, exit 0/1.

use futures_util::StreamExt;
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zrzur_cafe_box::voice::{jwt, room_name, Keys};

fn token(k: &Keys, who: &str) -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    jwt(
        k,
        json!({ "iss": k.key, "sub": who, "name": who, "nbf": t - 10, "exp": t + 600,
                "video": { "room": room_name(1), "roomJoin": true, "canPublish": true, "canSubscribe": true } }),
    )
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let db = args.next().expect("give the path of cafe.db");
    let url = args.next().unwrap_or_else(|| "ws://127.0.0.1:7880".into());
    let conn = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open cafe.db");
    let get = |k: &str| -> String { conn.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get(0)).expect(k) };
    let keys = Keys { key: get("voice_key"), secret: get("voice_secret") };
    let ok = match tokio::time::timeout(Duration::from_secs(40), probe(&url, &keys)).await {
        Ok(Ok(level)) if level > 1000.0 => {
            println!("PASS  voice: a tone sent through the box's voice server is heard (level {level:.0})");
            true
        }
        Ok(Ok(level)) => {
            println!("FAIL  voice: heard only silence (level {level:.0})");
            false
        }
        Ok(Err(e)) => {
            println!("FAIL  voice: {e:#}");
            false
        }
        Err(_) => {
            println!("FAIL  voice: nothing heard in 40 s");
            false
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}

/// The loudest 10 ms the listener heard in 5 s of the speaker's tone
async fn probe(url: &str, keys: &Keys) -> anyhow::Result<f64> {
    let (ear, mut events) = Room::connect(url, &token(keys, "probe-ear"), RoomOptions::default()).await?;
    let (mouth, _ev) = Room::connect(url, &token(keys, "probe-mouth"), RoomOptions::default()).await?;
    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 200);
    let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    mouth
        .local_participant()
        .publish_track(LocalTrack::Audio(track), TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() })
        .await?;
    let loudest = Arc::new(AtomicU64::new(0));
    let l = loudest.clone();
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            if let RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(t), .. } = e {
                let l = l.clone();
                tokio::spawn(async move {
                    let mut s = NativeAudioStream::new(t.rtc_track(), 48_000, 1);
                    while let Some(f) = s.next().await {
                        let rms = (f.data.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / f.data.len().max(1) as f64).sqrt();
                        l.fetch_max(rms as u64, Ordering::Relaxed);
                    }
                });
            }
        }
    });
    let start = Instant::now();
    let mut every = tokio::time::interval(Duration::from_millis(10));
    let mut n: u64 = 0;
    while start.elapsed() < Duration::from_secs(8) {
        every.tick().await;
        let data: Vec<i16> = (0..480).map(|i| ((((n * 480 + i) as f64) * 2.0 * std::f64::consts::PI * 440.0 / 48_000.0).sin() * 6000.0) as i16).collect();
        let _ = source.capture_frame(&AudioFrame { data: data.into(), sample_rate: 48_000, num_channels: 1, samples_per_channel: 480 }).await;
        n += 1;
    }
    let _ = mouth.close().await;
    let _ = ear.close().await;
    Ok(loudest.load(Ordering::Relaxed) as f64)
}
