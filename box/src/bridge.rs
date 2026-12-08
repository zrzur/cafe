//! Voice across the café's door: a café room's voice linked with a Zrzur
//! voice channel, so a friend at home (Zrzur, Zrzur Voice) and a player in
//! the café talk together.
//!
//! Off until the owner links a room with a channel *and* turns its voice on
//! (owner screen → Zrzur link). Then, while at least one player is in that
//! room's voice, the box joins the Zrzur channel as the café's bot and
//! carries the voices both ways:
//!
//! - **Zrzur → café: each person on their own.** Everyone speaking in the
//!   Zrzur channel joins the café room as their own voice (`zrzur-<id>`, their
//!   Zrzur name), passed on as it came: no mixing, no second noise filter, at
//!   the café's voice quality. Players see each one speak and can set each
//!   one's volume, as for a player in the café.
//! - **café → Zrzur: everyone in one clear voice.** The box hears the café
//!   room (as `zrzur`) and sends its players to Zrzur as the bot's one voice
//!   (Zrzur Voice plays one voice per person), mixed with headroom and a soft
//!   limit, so two loud players together are not clipped.
//!
//! A voice never goes back to the side it came from (no echo loop). The
//! bridge leaves both 30 s after the last café player left. Players see the
//! room marked as linked, and who is in it from Zrzur, before they join.

use crate::hub::Hub;
use crate::zrzur::Config;
use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use livekit::options::{AudioEncoding, TrackPublishOptions};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use zrzur_cafe_proto::{is_from_zrzur, outside_id, OutsidePerson};

/// The bridge's identity in the café room (it only listens there)
pub const IDENTITY: &str = zrzur_cafe_proto::BRIDGE_ID;
const RATE: u32 = 48_000;
const FRAME: usize = 480;
/// A café voice joins the mix once this much is buffered (absorbs jitter)
const PRIME: usize = 3 * FRAME;
/// More than this waiting: the oldest is dropped (keeps the delay low)
const MOST: usize = 20 * FRAME;
/// The café's voice sent to Zrzur: several people in one voice, so more
/// than one speaker's worth (Opus at 96 kb/s is clear for a mixed room)
const TO_ZRZUR_BITRATE: u64 = 96_000;
/// What one person speaking in Zrzur costs coming in (a guess, for the
/// owner's internet figure; Zrzur's apps send about this)
const FROM_ZRZUR_GUESS: u64 = 48_000;
/// Below this, the mix passes untouched; above, it bends softly to the top
const KNEE: f32 = 24_576.0;
/// How long the bridge stays with nobody from the café in the room
const LINGER: Duration = Duration::from_secs(30);
/// After a failure (internet down, bot not allowed), wait before trying again
const RETRY: Duration = Duration::from_secs(30);

/// Above the knee, bend the sum softly towards the top instead of cutting it
fn limit(v: i32) -> i16 {
    let x = v as f32;
    let a = x.abs();
    if a <= KNEE {
        return v as i16;
    }
    let room = i16::MAX as f32 - KNEE;
    let y = KNEE + room * ((a - KNEE) / room).tanh();
    y.copysign(x) as i16
}

/// The café's voices, mixed 10 ms at a time for Zrzur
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
        any.then(|| acc.iter().map(|v| limit(*v)).collect())
    }
}

/// Room options for the bridge's connections. `lan`: the café's own voice
/// server, where nothing asks the internet for our address
fn options(lan: Option<&str>, subscribe: bool) -> RoomOptions {
    let mut o = RoomOptions::default();
    o.auto_subscribe = subscribe;
    o.adaptive_stream = false;
    o.dynacast = false;
    if let Some(url) = lan {
        o.rtc_config.ice_servers = vec![livekit::webrtc::peer_connection_factory::IceServer {
            urls: vec![format!("stun:{}", url.trim_start_matches("ws://").trim_end_matches('/'))],
            username: String::new(),
            password: String::new(),
        }];
    }
    o
}

/// A voice we speak with in a room: frames pushed by hand, no processing
/// (what we pass on was cleaned where it was recorded)
async fn speak(room: &Room, bitrate: u64, red: bool) -> Result<NativeAudioSource> {
    let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 100);
    let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    let options = TrackPublishOptions {
        source: TrackSource::Microphone,
        dtx: true,
        red,
        audio_encoding: Some(AudioEncoding { max_bitrate: bitrate }),
        ..Default::default()
    };
    room.local_participant().publish_track(LocalTrack::Audio(track), options).await.context("publish")?;
    Ok(source)
}

/// Where the people from Zrzur go: the café room, its keys, its quality
#[derive(Clone)]
struct Cafe {
    url: String,
    keys: crate::voice::Keys,
    room: i64,
    bitrate: u64,
    /// 10 ms frames carried in from Zrzur (for the owner's internet figure)
    frames_in: Arc<AtomicU64>,
}

/// One person from Zrzur, speaking in the café room as themselves until
/// `stop` fires (or is dropped)
async fn carry(cafe: Cafe, person: OutsidePerson, track: RemoteAudioTrack, stop: oneshot::Receiver<()>) -> Result<()> {
    let token = crate::voice::bridge_token(&cafe.keys, cafe.room, Some((&person.id, &person.name)));
    let (room, _events) = Room::connect(&cafe.url, &token, options(Some(&cafe.url), false))
        .await
        .with_context(|| format!("{} into the café room", person.name))?;
    // the café's own network: no loss to cover, so no second copy (RED)
    let source = speak(&room, cafe.bitrate, false).await?;
    let mut voice = NativeAudioStream::new(track.rtc_track(), RATE as i32, 1);
    tokio::pin!(stop);
    loop {
        tokio::select! {
            f = voice.next() => match f {
                Some(f) => {
                    let _ = source.capture_frame(&f).await;
                    cafe.frames_in.fetch_add(1, Ordering::Relaxed);
                }
                None => break,
            },
            _ = &mut stop => break,
        }
    }
    let _ = room.close().await;
    Ok(())
}

/// The bridge in the Zrzur channel: the café's voice out, and each person
/// there carried into the café room
struct Zrzur {
    room: Arc<Room>,
    source: NativeAudioSource,
    reader: JoinHandle<()>,
}

impl Zrzur {
    async fn join(url: &str, token: &str, cafe: Cafe, people: Arc<Mutex<Vec<OutsidePerson>>>) -> Result<Zrzur> {
        let (room, mut events) = Room::connect(url, token, options(None, true)).await.with_context(|| format!("join {url}"))?;
        let room = Arc::new(room);
        // the internet: RED sends each bit of voice twice, so a lost packet
        // is not a gap
        let source = speak(&room, TO_ZRZUR_BITRATE, true).await?;
        let list = |room: &Room| -> Vec<OutsidePerson> {
            let mut v: Vec<OutsidePerson> = room
                .remote_participants()
                .values()
                .map(|p| {
                    let id = p.identity().as_str().to_string();
                    let name = if p.name().is_empty() { id.clone() } else { p.name().to_string() };
                    OutsidePerson { id: outside_id(&id), name }
                })
                .collect();
            v.sort_by_key(|p| p.name.to_lowercase());
            v
        };
        *people.lock() = list(&room);
        let r = room.clone();
        let reader = tokio::spawn(async move {
            // each person carried into the café: dropping the sender ends it
            let mut carried: HashMap<String, oneshot::Sender<()>> = HashMap::new();
            while let Some(e) = events.recv().await {
                match e {
                    RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(track), participant, publication } => {
                        if publication.source() != TrackSource::Microphone {
                            continue;
                        }
                        let who = participant.identity().as_str().to_string();
                        let name = if participant.name().is_empty() { who.clone() } else { participant.name().to_string() };
                        let person = OutsidePerson { id: outside_id(&who), name };
                        let (tx, rx) = oneshot::channel();
                        // a new track of the same person replaces the old one
                        carried.insert(who.clone(), tx);
                        let cafe = cafe.clone();
                        tokio::spawn(async move {
                            let name = person.name.clone();
                            if let Err(e) = carry(cafe, person, track, rx).await {
                                log::warn!("voice bridge: carrying {name}: {e:#}");
                            }
                        });
                    }
                    RoomEvent::TrackUnsubscribed { participant, publication, .. } => {
                        if publication.source() == TrackSource::Microphone {
                            carried.remove(participant.identity().as_str());
                        }
                    }
                    RoomEvent::ParticipantDisconnected(participant) => {
                        carried.remove(participant.identity().as_str());
                    }
                    RoomEvent::Disconnected { .. } => break,
                    _ => {}
                }
                *people.lock() = list(&r);
            }
            // leaving: everyone carried leaves the café room too
            drop(carried);
        });
        Ok(Zrzur { room, source, reader })
    }

    async fn send(&self, samples: Vec<i16>) {
        let frame = AudioFrame { data: samples.into(), sample_rate: RATE, num_channels: 1, samples_per_channel: FRAME as u32 };
        let _ = self.source.capture_frame(&frame).await;
    }

    async fn leave(self) {
        // aborting the reader drops its senders: the carried people leave
        self.reader.abort();
        let _ = self.room.close().await;
    }
}

/// The bridge's ear in the café room: hears the café's players (never the
/// people it carried in from Zrzur) and mixes them for Zrzur
struct Ear {
    room: Arc<Room>,
    reader: JoinHandle<()>,
}

impl Ear {
    async fn join(url: &str, token: &str, mix: Arc<Mutex<Mixer>>) -> Result<Ear> {
        let (room, mut events) = Room::connect(url, token, options(Some(url), true)).await.with_context(|| format!("join {url}"))?;
        let room = Arc::new(room);
        let reader = tokio::spawn(async move {
            let mut readers: HashMap<String, JoinHandle<()>> = HashMap::new();
            while let Some(e) = events.recv().await {
                match e {
                    RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(track), participant, publication } => {
                        let who = participant.identity().as_str().to_string();
                        // their voice came from Zrzur: it never goes back
                        if publication.source() != TrackSource::Microphone || is_from_zrzur(&who) {
                            continue;
                        }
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
            }
            for (_, t) in readers {
                t.abort();
            }
        });
        Ok(Ear { room, reader })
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
    let local = format!("ws://127.0.0.1:{port}");
    let cafe = Cafe {
        url: local.clone(),
        keys: keys.clone(),
        room,
        bitrate: hub.0.lock().await.bitrate() as u64,
        frames_in: Arc::new(AtomicU64::new(0)),
    };
    let from_cafe = Arc::new(Mutex::new(Mixer::default()));
    let outside = Arc::new(Mutex::new(Vec::<OutsidePerson>::new()));
    let ear = Ear::join(&local, &crate::voice::bridge_token(keys, room, None), from_cafe.clone()).await?;
    let remote = match Zrzur::join(&url, &token, cafe.clone(), outside.clone()).await {
        Ok(z) => z,
        Err(e) => {
            ear.leave().await;
            return Err(e);
        }
    };
    hub.0.lock().await.bridge_error.remove(&room);
    log::info!("voice bridge of room {room} on");
    let mut every = tokio::time::interval(Duration::from_millis(10));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    let mut shown: Vec<OutsidePerson> = vec![];
    let mut sent_bytes: u64 = 0;
    let mut ticks: u64 = 0;
    loop {
        every.tick().await;
        let up = from_cafe.lock().frame();
        if let Some(f) = up {
            remote.send(f).await;
            sent_bytes += TO_ZRZUR_BITRATE / 8 / 100;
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
        if ticks % 1000 == 0 {
            let came = cafe.frames_in.swap(0, Ordering::Relaxed) * (FROM_ZRZUR_GUESS / 8 / 100);
            if sent_bytes + came > 0 {
                let _ = hub.0.lock().await.db.add_net(sent_bytes + came);
            }
            sent_bytes = 0;
        }
        if remote.room.connection_state() == ConnectionState::Disconnected || ear.room.connection_state() == ConnectionState::Disconnected {
            break;
        }
    }
    remote.leave().await;
    ear.leave().await;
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
        assert_eq!(f[0], 2500, "two voices add up, untouched below the knee");
        m.remove("b");
        assert_eq!(m.frame().unwrap()[0], 1000);
    }

    #[test]
    fn loud_voices_together_bend_instead_of_clipping() {
        let mut m = Mixer::default();
        m.push("c", &[32_000; 3 * FRAME]);
        m.push("d", &[32_000; 3 * FRAME]);
        let top = m.frame().unwrap()[0];
        assert!(top > 30_000 && top <= i16::MAX, "{top}");
        m.push("e", &[-32_000; 3 * FRAME]);
        m.push("f", &[-32_000; 3 * FRAME]);
        m.remove("c");
        m.remove("d");
        assert!(m.frame().unwrap()[0] < -30_000);
        // the bend is smooth: louder in, louder out, never past the top
        let mut last = limit(0);
        for v in (0..200_000).step_by(997) {
            let y = limit(v);
            assert!(y >= last);
            last = y;
        }
        assert_eq!(limit(1_000_000_000), i16::MAX);
        assert_eq!(limit(KNEE as i32), KNEE as i16);
    }

    #[test]
    fn a_slow_voice_does_not_build_up_delay() {
        let mut m = Mixer::default();
        for _ in 0..100 {
            m.push("a", &[1; FRAME]);
        }
        assert!(m.voices["a"].0.len() <= MOST);
    }

    #[test]
    fn voices_from_zrzur_never_go_back() {
        assert!(is_from_zrzur(IDENTITY));
        assert!(is_from_zrzur(&outside_id("01M9ABC")));
        assert!(!is_from_zrzur("u12"));
    }
}
