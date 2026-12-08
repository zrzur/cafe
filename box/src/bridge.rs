//! Voice across the café's door: a café room's voice linked with a Zrzur
//! voice channel, so a friend at home (Zrzur, Zrzur Voice) and a player in
//! the café talk together.
//!
//! Off until the owner links a room with a channel *and* turns its voice on
//! (owner screen → Zrzur link). Then, while at least one player is in that
//! room's voice, the box joins the Zrzur channel as the café's bot and joins
//! the café room as `zrzur`, and carries the voices both ways:
//!
//! - everyone in the café room → one mixed voice into the Zrzur channel;
//! - everyone in the Zrzur channel → one mixed voice into the café room.
//!
//! A voice never goes back to the side it came from (no echo loop). The
//! bridge leaves both 30 s after the last café player left. Players see the
//! room marked as linked, and who is in it from Zrzur, before they join.

use crate::hub::Hub;
use crate::zrzur::Config;
use anyhow::{anyhow, Context, Result};
use livekit::options::{AudioEncoding, TrackPublishOptions};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

/// The bridge's identity in the café room (players hear it as the Zrzur side)
pub const IDENTITY: &str = zrzur_cafe_proto::BRIDGE_ID;
const RATE: u32 = 48_000;
const FRAME: usize = 480;
/// A voice starts to play once this much is buffered (absorbs network jitter)
const PRIME: usize = 3 * FRAME;
/// More than this waiting: the oldest is dropped (keeps the delay low)
const MOST: usize = 20 * FRAME;
/// The voice sent to Zrzur: the Zrzur app's own voice rate
const OUT_BITRATE: u64 = 64_000;
/// How long the bridge stays with nobody from the café in the room
const LINGER: Duration = Duration::from_secs(30);
/// After a failure (internet down, bot not allowed), wait before trying again
const RETRY: Duration = Duration::from_secs(30);

/// The voices of one side, mixed 10 ms at a time
#[derive(Default)]
pub struct Mixer {
    voices: HashMap<String, (VecDeque<i16>, bool)>,
}

impl Mixer {
    pub fn push(&mut self, who: &str, samples: &[i16]) {
        let (q, _) = self.voices.entry(who.to_string()).or_default();
        q.extend(samples.iter().copied());
        if q.len() > MOST {
            let extra = q.len() - MOST;
            q.drain(..extra);
        }
    }

    pub fn remove(&mut self, who: &str) {
        self.voices.remove(who);
    }

    /// The next 10 ms of everyone together; None while nobody speaks
    pub fn frame(&mut self) -> Option<Vec<i16>> {
        let mut acc = [0i32; FRAME];
        let mut any = false;
        for (q, playing) in self.voices.values_mut() {
            if !*playing {
                if q.len() < PRIME {
                    continue;
                }
                *playing = true;
            }
            if q.len() < FRAME {
                // ran dry: wait to fill up again
                *playing = false;
                continue;
            }
            for (a, s) in acc.iter_mut().zip(q.drain(..FRAME)) {
                *a += s as i32;
            }
            any = true;
        }
        any.then(|| acc.iter().map(|v| (*v).clamp(i16::MIN as i32, i16::MAX as i32) as i16).collect())
    }
}

/// One side of the bridge: a room joined, our voice in it, and its people's
/// voices collected
struct Side {
    room: Arc<Room>,
    source: NativeAudioSource,
    reader: JoinHandle<()>,
}

impl Side {
    async fn join(url: &str, token: &str, lan_stun: bool, mix: Arc<Mutex<Mixer>>, people: Option<Arc<Mutex<Vec<String>>>>) -> Result<Side> {
        let mut options = RoomOptions::default();
        options.auto_subscribe = true;
        options.adaptive_stream = false;
        options.dynacast = false;
        if lan_stun {
            // the café side: nothing asks the internet for our address
            options.rtc_config.ice_servers = vec![livekit::webrtc::peer_connection_factory::IceServer {
                urls: vec![format!("stun:{}", url.trim_start_matches("ws://").trim_end_matches('/'))],
                username: String::new(),
                password: String::new(),
            }];
        }
        let (room, mut events) = Room::connect(url, token, options).await.with_context(|| format!("join {url}"))?;
        let room = Arc::new(room);
        let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 200);
        let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
        let options = TrackPublishOptions {
            source: TrackSource::Microphone,
            dtx: true,
            red: true,
            audio_encoding: Some(AudioEncoding { max_bitrate: OUT_BITRATE }),
            ..Default::default()
        };
        room.local_participant().publish_track(LocalTrack::Audio(track), options).await.context("publish")?;
        let names = |room: &Room| -> Vec<String> {
            let mut v: Vec<String> = room
                .remote_participants()
                .values()
                .map(|p| if p.name().is_empty() { p.identity().as_str().to_string() } else { p.name().to_string() })
                .collect();
            v.sort_by_key(|n| n.to_lowercase());
            v
        };
        if let Some(p) = &people {
            *p.lock() = names(&room);
        }
        let r = room.clone();
        let reader = tokio::spawn(async move {
            let mut readers: HashMap<String, JoinHandle<()>> = HashMap::new();
            while let Some(e) = events.recv().await {
                match e {
                    RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(track), participant, publication } => {
                        if publication.source() != TrackSource::Microphone {
                            continue;
                        }
                        let who = participant.identity().as_str().to_string();
                        let (m, id) = (mix.clone(), who.clone());
                        let task = tokio::spawn(async move {
                            let mut stream = NativeAudioStream::new(track.rtc_track(), RATE as i32, 1);
                            while let Some(f) = stream.next().await {
                                m.lock().push(&id, &f.data);
                            }
                        });
                        if let Some(old) = readers.insert(who, task) {
                            old.abort();
                        }
                    }
                    RoomEvent::TrackUnsubscribed { participant, .. } | RoomEvent::ParticipantDisconnected(participant) => {
                        let who = participant.identity().as_str().to_string();
                        if let Some(t) = readers.remove(&who) {
                            t.abort();
                        }
                        mix.lock().remove(&who);
                    }
                    RoomEvent::Disconnected { .. } => break,
                    _ => {}
                }
                if let Some(p) = &people {
                    *p.lock() = names(&r);
                }
            }
            for (_, t) in readers {
                t.abort();
            }
        });
        Ok(Side { room, source, reader })
    }

    async fn send(&self, samples: Vec<i16>) {
        let frame = AudioFrame { data: samples.into(), sample_rate: RATE, num_channels: 1, samples_per_channel: FRAME as u32 };
        let _ = self.source.capture_frame(&frame).await;
    }

    async fn leave(self) {
        self.reader.abort();
        let _ = self.room.close().await;
    }
}

/// Ask Zrzur for a voice token for the channel, as the café's bot
async fn zrzur_voice(http: &reqwest::Client, c: &Config, channel: &str) -> Result<(String, String)> {
    let api = c.api.trim_end_matches('/');
    let root: Value = http.get(format!("{api}/")).send().await?.error_for_status()?.json().await?;
    let node = root["features"]["livekit"]["nodes"]
        .as_array()
        .and_then(|n| n.first())
        .and_then(|n| n["name"].as_str())
        .ok_or_else(|| anyhow!("this Zrzur server has no voice"))?
        .to_string();
    let r = http
        .post(format!("{api}/channels/{channel}/join_call"))
        .header("x-bot-token", &c.token)
        .json(&json!({ "node": node }))
        .send()
        .await?;
    if !r.status().is_success() {
        let body = r.text().await.unwrap_or_default();
        return Err(anyhow!("Zrzur refused the voice channel: {}", body.chars().take(200).collect::<String>()));
    }
    let v: Value = r.json().await?;
    let url = v["url"].as_str().ok_or_else(|| anyhow!("no voice url"))?.to_string();
    let token = v["token"].as_str().ok_or_else(|| anyhow!("no voice token"))?.to_string();
    Ok((url, token))
}

/// One linked room's bridge, running
struct Running {
    task: JoinHandle<()>,
    empty_since: Option<Instant>,
}

/// What the owner screen shows per linked room
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct State {
    pub on: bool,
    pub error: String,
}

/// Watch the linked rooms for as long as the box runs
pub async fn run(hub: Hub) {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().unwrap_or_default();
    let mut running: HashMap<i64, Running> = HashMap::new();
    let mut failed: HashMap<i64, Instant> = HashMap::new();
    let mut every = tokio::time::interval(Duration::from_secs(2));
    loop {
        every.tick().await;
        let (config, links, busy, keys, port) = {
            let mut s = hub.0.lock().await;
            let config = Config::load(&s.db);
            let links: HashMap<i64, String> = if config.is_some() { s.db.voice_links().unwrap_or_default().into_iter().collect() } else { HashMap::new() };
            // players see which rooms are linked, before they join
            let before = s.outside.len();
            s.outside.retain(|room, _| links.contains_key(room));
            let mut changed = before != s.outside.len();
            for room in links.keys() {
                if !s.outside.contains_key(room) {
                    s.outside.insert(*room, vec![]);
                    changed = true;
                }
            }
            if changed {
                s.send_rooms();
            }
            let busy: HashMap<i64, usize> = links.keys().map(|r| (*r, s.conns.values().filter(|c| c.user.is_some() && c.voice == Some(*r)).count())).collect();
            (config, links, busy, s.voice.keys().clone(), crate::voice::VOICE_PORT)
        };
        // stop what is no longer linked, or empty for a while
        let mut stop = vec![];
        for (room, r) in running.iter_mut() {
            if r.task.is_finished() {
                // it ended by itself: an error; try again a little later
                failed.insert(*room, Instant::now());
                stop.push(*room);
                continue;
            }
            if !links.contains_key(room) {
                stop.push(*room);
                continue;
            }
            if busy.get(room).copied().unwrap_or(0) == 0 {
                let since = *r.empty_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= LINGER {
                    stop.push(*room);
                }
            } else {
                r.empty_since = None;
            }
        }
        for room in stop {
            if let Some(r) = running.remove(&room) {
                r.task.abort();
                log::info!("voice bridge of room {room} stopped");
            }
            let mut s = hub.0.lock().await;
            if let Some(v) = s.outside.get_mut(&room) {
                if !v.is_empty() {
                    v.clear();
                    s.send_rooms();
                }
            }
        }
        // start where players are in a linked room
        let Some(config) = config else { continue };
        for (room, channel) in &links {
            if running.contains_key(room) || busy.get(room).copied().unwrap_or(0) == 0 {
                continue;
            }
            if failed.get(room).is_some_and(|at| at.elapsed() < RETRY) {
                continue;
            }
            let (hub2, http2, config2, keys2, channel2, room2) = (hub.clone(), http.clone(), config.clone(), keys.clone(), channel.clone(), *room);
            log::info!("voice bridge of room {room} starting (channel {channel})");
            let task = tokio::spawn(async move {
                if let Err(e) = bridge(&hub2, &http2, &config2, &keys2, port, room2, &channel2).await {
                    log::warn!("voice bridge of room {room2}: {e:#}");
                    hub2.0.lock().await.bridge_error.insert(room2, format!("{e:#}"));
                }
            });
            running.insert(*room, Running { task, empty_since: None });
        }
    }
}

/// Carry the voices of one café room and one Zrzur channel both ways until stopped
async fn bridge(hub: &Hub, http: &reqwest::Client, c: &Config, keys: &crate::voice::Keys, port: u16, room: i64, channel: &str) -> Result<()> {
    let (url, token) = zrzur_voice(http, c, channel).await?;
    let from_cafe = Arc::new(Mutex::new(Mixer::default()));
    let from_zrzur = Arc::new(Mutex::new(Mixer::default()));
    let outside = Arc::new(Mutex::new(Vec::<String>::new()));
    let remote = Side::join(&url, &token, false, from_zrzur.clone(), Some(outside.clone())).await?;
    let local = match Side::join(&format!("ws://127.0.0.1:{port}"), &crate::voice::bridge_token(keys, room), true, from_cafe.clone(), None).await {
        Ok(s) => s,
        Err(e) => {
            remote.leave().await;
            return Err(e);
        }
    };
    hub.0.lock().await.bridge_error.remove(&room);
    log::info!("voice bridge of room {room} on");
    let mut every = tokio::time::interval(Duration::from_millis(10));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    let mut shown: Vec<String> = vec![];
    let mut sent_bytes: u64 = 0;
    let mut ticks: u64 = 0;
    loop {
        every.tick().await;
        let up = from_cafe.lock().frame();
        if let Some(f) = up {
            remote.send(f).await;
            sent_bytes += OUT_BITRATE / 8 / 100;
        }
        let down = from_zrzur.lock().frame();
        if let Some(f) = down {
            local.send(f).await;
            // what comes in from Zrzur costs about as much
            sent_bytes += OUT_BITRATE / 8 / 100;
        }
        ticks += 1;
        // twice a second: who is in the channel; every 10 s: the internet used
        if ticks % 50 == 0 {
            let now = outside.lock().clone();
            if now != shown {
                shown = now.clone();
                let mut s = hub.0.lock().await;
                s.outside.insert(room, now);
                s.send_rooms();
            }
        }
        if ticks % 1000 == 0 && sent_bytes > 0 {
            let _ = hub.0.lock().await.db.add_net(sent_bytes);
            sent_bytes = 0;
        }
        if remote.room.connection_state() == ConnectionState::Disconnected || local.room.connection_state() == ConnectionState::Disconnected {
            break;
        }
    }
    remote.leave().await;
    local.leave().await;
    Err(anyhow!("a side of the bridge disconnected"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voices_mix_after_a_short_buffer() {
        let mut m = Mixer::default();
        m.push("a", &[1000; FRAME]);
        assert!(m.frame().is_none(), "waits for a little buffer first");
        m.push("a", &[1000; 2 * FRAME]);
        m.push("b", &[1500; 3 * FRAME]);
        let f = m.frame().unwrap();
        assert_eq!(f.len(), FRAME);
        assert_eq!(f[0], 2500, "two voices add up");
        m.remove("b");
        assert_eq!(m.frame().unwrap()[0], 1000);
        m.push("c", &[32_000; 3 * FRAME]);
        m.push("d", &[32_000; 3 * FRAME]);
        m.remove("a");
        assert_eq!(m.frame().unwrap()[0], i16::MAX, "two loud voices clip, they do not wrap");
    }

    #[test]
    fn a_slow_voice_does_not_build_up_delay() {
        let mut m = Mixer::default();
        for _ in 0..100 {
            m.push("a", &[1; FRAME]);
        }
        assert!(m.voices["a"].0.len() <= MOST);
    }
}
