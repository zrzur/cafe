//! The box's heart: who is connected from which PC, who is signed in, who is
//! in which room's voice, and what each message does.

use crate::db::Db;
use crate::voice;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex};
use zrzur_cafe_proto::{self as proto, Message, Person, Problem, Room, ToBox, ToPlayer, User, Voice};

pub type Tx = mpsc::UnboundedSender<ToPlayer>;

pub struct Conn {
    pub tx: Tx,
    pub pc: String,
    pub user: Option<User>,
    pub session: Option<String>,
    pub voice: Option<i64>,
    pub muted: bool,
    pub deafened: bool,
    /// When this PC signed in (unix seconds; 0 while not signed in)
    pub since: i64,
}

/// One line of the owner screen's activity list
#[derive(Debug, Clone, serde::Serialize)]
pub struct Activity {
    pub at: i64,
    /// signin, signup, signout, left, voice_join, voice_leave, kicked,
    /// banned, muted, unmuted, announce, deleted, cleared, pin
    pub kind: String,
    pub name: String,
    pub pc: String,
    pub detail: String,
}

/// Lines kept in the activity list
const ACTIVITY: usize = 300;

pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Wrong PINs per name: five, then a minute's wait
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(60);
/// How long a player who dropped off the box keeps their place in voice
const GRACE: Duration = Duration::from_secs(20);

pub struct State {
    pub db: Db,
    pub cafe: String,
    pub conns: HashMap<u64, Conn>,
    next: u64,
    tries: HashMap<String, (u32, Instant)>,
    /// Muted by the owner (chat and voice), until the box restarts
    pub owner_muted: HashSet<i64>,
    pub voice: voice::Server,
    /// The link with a Zrzur server (off until the owner sets it up)
    pub link: crate::zrzur::Link,
    /// What happened lately, newest last (for the owner)
    pub activity: std::collections::VecDeque<Activity>,
}

#[derive(Clone)]
pub struct Hub(pub Arc<Mutex<State>>);

impl Hub {
    pub fn new(db: Db, cafe: String, voice: voice::Server) -> Self {
        let activity = db.activity(ACTIVITY as i64).unwrap_or_default().into();
        Hub(Arc::new(Mutex::new(State {
            db,
            cafe,
            conns: HashMap::new(),
            next: 1,
            tries: HashMap::new(),
            owner_muted: HashSet::new(),
            voice,
            link: crate::zrzur::Link::default(),
            activity,
        })))
    }

    pub async fn connect(&self, tx: Tx) -> u64 {
        let mut s = self.0.lock().await;
        let id = s.next;
        s.next += 1;
        s.conns.insert(id, Conn { tx, pc: String::new(), user: None, session: None, voice: None, muted: false, deafened: false, since: 0 });
        id
    }

    pub async fn disconnect(&self, id: u64) {
        let mut s = self.0.lock().await;
        if let Some(c) = s.conns.remove(&id) {
            if let Some(u) = &c.user {
                s.log("left", &u.name, &c.pc, "");
                s.send_people();
                if let Some(room) = c.voice {
                    s.send_rooms();
                    // Gone from the box but maybe still in the voice server,
                    // hearing the room unseen: take them out of it, unless
                    // they are back by then (a short network drop: the app
                    // comes back by itself and rejoins).
                    let (hub, user) = (self.0.clone(), u.id);
                    tokio::spawn(async move {
                        tokio::time::sleep(GRACE).await;
                        let s = hub.lock().await;
                        let back = s.conns.values().any(|c| c.user.as_ref().is_some_and(|x| x.id == user) && c.voice == Some(room));
                        if !back {
                            let _ = s.voice.remove(room, user).await;
                        }
                    });
                }
            }
        }
    }

    pub async fn handle(&self, id: u64, msg: ToBox) {
        let mut s = self.0.lock().await;
        let reply = s.handle(id, msg);
        if let Some(r) = reply {
            s.send(id, r);
        }
    }
}

impl State {
    /// Note something for the owner's activity list
    pub fn log(&mut self, kind: &'static str, name: &str, pc: &str, detail: &str) {
        if self.activity.len() >= ACTIVITY {
            self.activity.pop_front();
        }
        let a = Activity { at: unix_now(), kind: kind.to_string(), name: name.to_string(), pc: pc.to_string(), detail: detail.to_string() };
        if let Err(e) = self.db.add_activity(&a, 1000) {
            log::warn!("activity not kept: {e:#}");
        }
        self.activity.push_back(a);
    }

    fn pc_of(&self, id: u64) -> String {
        self.conns.get(&id).map(|c| c.pc.clone()).unwrap_or_default()
    }

    pub fn room_name(&self, room: i64) -> String {
        self.db.rooms().unwrap_or_default().into_iter().find(|(r, _)| *r == room).map(|(_, n)| n).unwrap_or_default()
    }

    pub fn send(&self, id: u64, m: ToPlayer) {
        if let Some(c) = self.conns.get(&id) {
            let _ = c.tx.send(m);
        }
    }

    fn signed_in(&self) -> impl Iterator<Item = &Conn> {
        self.conns.values().filter(|c| c.user.is_some())
    }

    pub fn broadcast(&self, m: &ToPlayer) {
        for c in self.signed_in() {
            let _ = c.tx.send(m.clone());
        }
    }

    pub fn rooms_now(&self) -> Vec<Room> {
        let rooms = self.db.rooms().unwrap_or_default();
        rooms
            .into_iter()
            .map(|(id, name)| {
                let mut voice: Vec<Voice> = self
                    .signed_in()
                    .filter(|c| c.voice == Some(id))
                    .map(|c| {
                        let user = c.user.clone().unwrap();
                        let muted = c.muted || self.owner_muted.contains(&user.id);
                        Voice { user, muted, deafened: c.deafened }
                    })
                    .collect();
                voice.sort_by(|a, b| a.user.name.to_lowercase().cmp(&b.user.name.to_lowercase()));
                Room { id, name, voice }
            })
            .collect()
    }

    pub fn people_now(&self) -> Vec<Person> {
        let mut v: Vec<Person> = self.signed_in().map(|c| Person { user: c.user.clone().unwrap(), pc: c.pc.clone() }).collect();
        v.sort_by(|a, b| a.user.name.to_lowercase().cmp(&b.user.name.to_lowercase()));
        v
    }

    pub fn send_rooms(&self) {
        self.broadcast(&ToPlayer::Rooms { rooms: self.rooms_now() });
    }

    pub fn send_people(&self) {
        self.broadcast(&ToPlayer::People { people: self.people_now() });
    }

    /// Sign this connection in as `user`; the same account on another PC is signed out
    fn sign_in(&mut self, id: u64, user: User, session: String, kind: &'static str) -> Option<ToPlayer> {
        let others: Vec<u64> = self.conns.iter().filter(|(k, c)| **k != id && c.user.as_ref().map(|u| u.id) == Some(user.id)).map(|(k, _)| *k).collect();
        for k in others {
            self.send(k, ToPlayer::SignedOut { reason: Problem::ElsewhereSignedIn });
            if let Some(c) = self.conns.get_mut(&k) {
                c.user = None;
                c.session = None;
                c.voice = None;
            }
        }
        let c = self.conns.get_mut(&id)?;
        let back = c.user.as_ref().map(|u| u.id) == Some(user.id);
        c.user = Some(user.clone());
        c.session = Some(session.clone());
        if !back {
            c.since = unix_now();
        }
        let pc = c.pc.clone();
        let _ = self.db.seen(user.id);
        if !back && kind != "" {
            self.log(kind, &user.name, &pc, "");
        }
        let settings = self.db.settings(user.id).ok().flatten();
        let welcome = ToPlayer::Welcome { me: user, session, settings };
        self.send(id, welcome);
        self.send(id, ToPlayer::Rooms { rooms: self.rooms_now() });
        self.send_people();
        None
    }

    fn too_many_tries(&mut self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        match self.tries.get(&key) {
            Some((n, at)) if *n >= TRIES && at.elapsed() < WAIT => true,
            Some((_, at)) if at.elapsed() >= WAIT => {
                self.tries.remove(&key);
                false
            }
            _ => false,
        }
    }

    fn wrong_try(&mut self, name: &str) {
        let e = self.tries.entry(name.trim().to_lowercase()).or_insert((0, Instant::now()));
        e.0 += 1;
        e.1 = Instant::now();
    }

    fn user_of(&self, id: u64) -> Option<User> {
        self.conns.get(&id).and_then(|c| c.user.clone())
    }

    fn handle(&mut self, id: u64, msg: ToBox) -> Option<ToPlayer> {
        let problem = |p| Some(ToPlayer::Problem { problem: p });
        match msg {
            ToBox::Ping => Some(ToPlayer::Pong),
            ToBox::Hello { protocol, pc } => {
                if let Some(c) = self.conns.get_mut(&id) {
                    c.pc = pc.chars().take(40).collect();
                }
                if protocol != proto::PROTOCOL {
                    return problem(Problem::OldApp);
                }
                Some(ToPlayer::Cafe { name: self.cafe.clone(), protocol: proto::PROTOCOL })
            }
            ToBox::Register { name, pin } => match self.db.register(&name, &pin) {
                Ok(Ok(user)) => {
                    let session = self.db.new_session(user.id).ok()?;
                    self.sign_in(id, user, session, "signup")
                }
                Ok(Err(p)) => problem(p),
                Err(e) => {
                    log::error!("register: {e}");
                    None
                }
            },
            ToBox::SignIn { name, pin } => {
                if self.too_many_tries(&name) {
                    return problem(Problem::TooManyTries);
                }
                match self.db.sign_in(&name, &pin) {
                    Ok(Ok(user)) => {
                        self.tries.remove(&name.trim().to_lowercase());
                        let session = self.db.new_session(user.id).ok()?;
                        self.sign_in(id, user, session, "signin")
                    }
                    Ok(Err(p)) => {
                        if p == Problem::WrongNameOrPin {
                            self.wrong_try(&name);
                        }
                        problem(p)
                    }
                    Err(e) => {
                        log::error!("sign in: {e}");
                        None
                    }
                }
            }
            ToBox::Resume { session } => match self.db.session(&session) {
                Ok(Some(user)) => self.sign_in(id, user, session, "signin"),
                _ => problem(Problem::SessionOver),
            },
            ToBox::SignOut => {
                let (session, was_voice, who) = {
                    let c = self.conns.get_mut(&id)?;
                    c.since = 0;
                    (c.session.take(), c.voice.take().is_some(), c.user.take())
                };
                if let Some(u) = who {
                    let pc = self.pc_of(id);
                    self.log("signout", &u.name, &pc, "");
                }
                if let Some(s) = session {
                    let _ = self.db.end_session(&s);
                }
                self.send_people();
                if was_voice {
                    self.send_rooms();
                }
                Some(ToPlayer::SignedOut { reason: Problem::NotSignedIn })
            }
            ToBox::Say { room, text } => {
                let Some(user) = self.user_of(id) else { return problem(Problem::NotSignedIn) };
                let text = text.trim();
                if text.is_empty() {
                    return problem(Problem::MessageEmpty);
                }
                if text.chars().count() > proto::MESSAGE_MAX {
                    return problem(Problem::MessageLong);
                }
                if self.owner_muted.contains(&user.id) {
                    return problem(Problem::Muted);
                }
                if !self.db.room_exists(room).unwrap_or(false) {
                    return problem(Problem::NoSuchRoom);
                }
                match self.db.add_message(room, &user, text) {
                    Ok(message) => {
                        // a linked room: the message also goes to its Zrzur channel
                        if self.db.queue_out(&message).unwrap_or(false) {
                            self.link.wake.notify_one();
                        }
                        self.broadcast(&ToPlayer::Message { message });
                        None
                    }
                    Err(e) => {
                        log::error!("message: {e}");
                        None
                    }
                }
            }
            ToBox::History { room } => {
                if self.user_of(id).is_none() {
                    return problem(Problem::NotSignedIn);
                }
                let messages: Vec<Message> = self.db.history(room).unwrap_or_default();
                Some(ToPlayer::History { room, messages })
            }
            ToBox::JoinVoice { room } => {
                let Some(user) = self.user_of(id) else { return problem(Problem::NotSignedIn) };
                if !self.db.room_exists(room).unwrap_or(false) {
                    return problem(Problem::NoSuchRoom);
                }
                if !self.voice.running() {
                    return problem(Problem::VoiceDown);
                }
                let may_speak = !self.owner_muted.contains(&user.id);
                let token = voice::player_token(self.voice.keys(), room, user.id, &user.name, may_speak);
                let was = self.conns.get_mut(&id).and_then(|c| c.voice.replace(room));
                if was != Some(room) {
                    let (pc, rn) = (self.pc_of(id), self.room_name(room));
                    self.log("voice_join", &user.name, &pc, &rn);
                }
                self.send(id, ToPlayer::Voice { room, port: voice::VOICE_PORT, token });
                self.send_rooms();
                None
            }
            ToBox::LeaveVoice => {
                let c = self.conns.get_mut(&id)?;
                if let Some(room) = c.voice.take() {
                    let name = c.user.as_ref().map(|u| u.name.clone()).unwrap_or_default();
                    let (pc, rn) = (self.pc_of(id), self.room_name(room));
                    self.log("voice_leave", &name, &pc, &rn);
                    self.send(id, ToPlayer::VoiceLeft);
                    self.send_rooms();
                }
                None
            }
            ToBox::SaveSettings { settings } => {
                let Some(user) = self.user_of(id) else { return problem(Problem::NotSignedIn) };
                if let Err(e) = self.db.save_settings(user.id, &settings) {
                    log::error!("settings: {e}");
                }
                None
            }
            ToBox::VoiceState { muted, deafened } => {
                let c = self.conns.get_mut(&id)?;
                c.muted = muted;
                c.deafened = deafened;
                if c.voice.is_some() {
                    self.send_rooms();
                }
                None
            }
        }
    }

    /// The owner's announcement: to everyone, or to one PC
    pub fn announce(&self, text: &str, pc: Option<&str>) -> usize {
        let m = ToPlayer::Announcement { text: text.trim().chars().take(500).collect() };
        let mut n = 0;
        for c in self.conns.values() {
            if pc.map(|p| p.eq_ignore_ascii_case(&c.pc)).unwrap_or(true) {
                let _ = c.tx.send(m.clone());
                n += 1;
            }
        }
        n
    }

    /// Sign out every connection of this account (removed or banned by the owner)
    pub fn sign_out_user(&mut self, user: i64, reason: Problem) -> Vec<i64> {
        let mut rooms = vec![];
        let ids: Vec<u64> = self.conns.iter().filter(|(_, c)| c.user.as_ref().map(|u| u.id) == Some(user)).map(|(k, _)| *k).collect();
        for k in ids {
            self.send(k, ToPlayer::SignedOut { reason });
            if let Some(c) = self.conns.get_mut(&k) {
                c.user = None;
                if let Some(s) = c.session.take() {
                    let _ = self.db.end_session(&s);
                }
                if let Some(r) = c.voice.take() {
                    rooms.push(r);
                }
            }
        }
        self.send_people();
        self.send_rooms();
        rooms
    }

    /// The voice room this account is in now, if any
    pub fn voice_room_of(&self, user: i64) -> Option<i64> {
        self.signed_in().find(|c| c.user.as_ref().map(|u| u.id) == Some(user)).and_then(|c| c.voice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> Hub {
        let keys = voice::Keys { key: "k".into(), secret: "s".repeat(32) };
        Hub::new(Db::memory().unwrap(), "Test café".into(), voice::Server::none(keys))
    }

    async fn player(h: &Hub) -> (u64, mpsc::UnboundedReceiver<ToPlayer>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let id = h.connect(tx).await;
        h.handle(id, ToBox::Hello { protocol: proto::PROTOCOL, pc: "PC-07".into() }).await;
        (id, rx)
    }

    fn drain(rx: &mut mpsc::UnboundedReceiver<ToPlayer>) -> Vec<ToPlayer> {
        let mut v = vec![];
        while let Ok(m) = rx.try_recv() {
            v.push(m);
        }
        v
    }

    #[tokio::test]
    async fn register_chat_and_see_each_other() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        let (b, mut rb) = player(&h).await;
        assert!(matches!(drain(&mut ra)[0], ToPlayer::Cafe { .. }));
        h.handle(a, ToBox::Register { name: "Sami".into(), pin: "1234".into() }).await;
        h.handle(b, ToBox::Register { name: "Lina".into(), pin: "4321".into() }).await;
        let got = drain(&mut ra);
        assert!(got.iter().any(|m| matches!(m, ToPlayer::Welcome { me, .. } if me.name == "Sami")));
        assert!(got.iter().any(|m| matches!(m, ToPlayer::People { people } if people.len() == 2)));
        let room = h.0.lock().await.db.rooms().unwrap()[0].0;
        h.handle(b, ToBox::Say { room, text: "  هلا شباب  ".into() }).await;
        let got = drain(&mut ra);
        assert!(got.iter().any(|m| matches!(m, ToPlayer::Message { message } if message.text == "هلا شباب" && message.author.name == "Lina")));
        drain(&mut rb);
        h.handle(b, ToBox::History { room }).await;
        assert!(matches!(&drain(&mut rb)[0], ToPlayer::History { messages, .. } if messages.len() == 1));
    }

    #[tokio::test]
    async fn not_signed_in_cannot_write() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        drain(&mut ra);
        h.handle(a, ToBox::Say { room: 1, text: "x".into() }).await;
        assert_eq!(drain(&mut ra), vec![ToPlayer::Problem { problem: Problem::NotSignedIn }]);
    }

    #[tokio::test]
    async fn five_wrong_pins_then_wait() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        h.handle(a, ToBox::Register { name: "Omar".into(), pin: "1111".into() }).await;
        h.handle(a, ToBox::SignOut).await;
        for _ in 0..TRIES {
            h.handle(a, ToBox::SignIn { name: "omar".into(), pin: "0000".into() }).await;
        }
        drain(&mut ra);
        h.handle(a, ToBox::SignIn { name: "Omar".into(), pin: "1111".into() }).await;
        assert_eq!(drain(&mut ra), vec![ToPlayer::Problem { problem: Problem::TooManyTries }], "even the right PIN waits");
    }

    #[tokio::test]
    async fn one_account_one_pc() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        let (b, mut rb) = player(&h).await;
        h.handle(a, ToBox::Register { name: "Hadi".into(), pin: "1234".into() }).await;
        drain(&mut ra);
        h.handle(b, ToBox::SignIn { name: "Hadi".into(), pin: "1234".into() }).await;
        assert!(drain(&mut ra).contains(&ToPlayer::SignedOut { reason: Problem::ElsewhereSignedIn }));
        assert!(drain(&mut rb).iter().any(|m| matches!(m, ToPlayer::Welcome { .. })));
    }

    #[tokio::test]
    async fn resume_after_the_connection_drops() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        h.handle(a, ToBox::Register { name: "Rami".into(), pin: "1234".into() }).await;
        let session = drain(&mut ra).into_iter().find_map(|m| if let ToPlayer::Welcome { session, .. } = m { Some(session) } else { None }).unwrap();
        h.disconnect(a).await;
        let (b, mut rb) = player(&h).await;
        drain(&mut rb);
        h.handle(b, ToBox::Resume { session }).await;
        assert!(drain(&mut rb).iter().any(|m| matches!(m, ToPlayer::Welcome { me, .. } if me.name == "Rami")));
        h.handle(b, ToBox::Resume { session: "nope".into() }).await;
        assert_eq!(drain(&mut rb), vec![ToPlayer::Problem { problem: Problem::SessionOver }]);
    }

    #[tokio::test]
    async fn owner_mute_stops_chat_and_announcements_reach_one_pc() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        h.handle(a, ToBox::Register { name: "Zaid".into(), pin: "1234".into() }).await;
        let (uid, room) = {
            let s = h.0.lock().await;
            (s.db.users().unwrap()[0].0.id, s.db.rooms().unwrap()[0].0)
        };
        h.0.lock().await.owner_muted.insert(uid);
        drain(&mut ra);
        h.handle(a, ToBox::Say { room, text: "hi".into() }).await;
        assert_eq!(drain(&mut ra), vec![ToPlayer::Problem { problem: Problem::Muted }]);
        let (_b, mut rb) = player(&h).await;
        drain(&mut rb);
        assert_eq!(h.0.lock().await.announce("Tournament at 8", Some("pc-07")), 2);
        assert_eq!(h.0.lock().await.announce("x", Some("PC-99")), 0);
        assert!(drain(&mut ra).contains(&ToPlayer::Announcement { text: "Tournament at 8".into() }));
    }

    #[tokio::test]
    async fn no_voice_server_says_so() {
        let h = hub();
        let (a, mut ra) = player(&h).await;
        h.handle(a, ToBox::Register { name: "Nour".into(), pin: "1234".into() }).await;
        drain(&mut ra);
        h.handle(a, ToBox::JoinVoice { room: 1 }).await;
        assert_eq!(drain(&mut ra), vec![ToPlayer::Problem { problem: Problem::VoiceDown }]);
    }
}
