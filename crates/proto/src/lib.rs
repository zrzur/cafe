//! What the café box and the player app say to each other.
//!
//! Finding the box: a player sends [`DISCOVER_ASK`] as a UDP broadcast to
//! [`DISCOVER_PORT`]; every box on the network answers with a [`BoxInfo`] in
//! JSON. Then the player opens a WebSocket to `ws://<box>:<port>/ws` and the
//! two speak [`ToBox`] / [`ToPlayer`] in JSON, one message per frame.
//!
//! Everything stays on the café's own network: no message here ever goes to
//! the internet.

use serde::{Deserialize, Serialize};

/// The protocol's version: a player and a box with different numbers tell the
/// player to take the app from the box again
pub const PROTOCOL: u32 = 1;
pub const DISCOVER_PORT: u16 = 47800;
pub const DISCOVER_ASK: &[u8] = b"ZRZUR-CAFE?1";
pub const BOX_PORT: u16 = 47801;
/// The owner screen: on the box itself only (127.0.0.1)
pub const OWNER_PORT: u16 = 47802;

/// Names: 2 to 20 letters, digits, space, `_` `-` `.`; any script (Arabic too)
pub const NAME_MIN: usize = 2;
pub const NAME_MAX: usize = 20;
/// PIN: 4 to 8 digits
pub const PIN_MIN: usize = 4;
pub const PIN_MAX: usize = 8;
pub const MESSAGE_MAX: usize = 2000;

/// A box's answer to a player looking for it
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct BoxInfo {
    pub cafe: String,
    pub port: u16,
    pub protocol: u32,
    pub version: String,
}

/// Is this a name people may take? Returns the trimmed name.
pub fn check_name(name: &str) -> Result<String, Problem> {
    let name = name.trim();
    let n = name.chars().count();
    if !(NAME_MIN..=NAME_MAX).contains(&n) {
        return Err(Problem::NameLength);
    }
    if !name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.')) {
        return Err(Problem::NameLetters);
    }
    Ok(name.to_string())
}

pub fn check_pin(pin: &str) -> Result<(), Problem> {
    if (PIN_MIN..=PIN_MAX).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err(Problem::PinShape)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToBox {
    /// First message: who is asking and from which PC (its computer name)
    Hello { protocol: u32, pc: String },
    Register { name: String, pin: String },
    SignIn { name: String, pin: String },
    /// Sign in again after the connection dropped (the session from `Welcome`)
    Resume { session: String },
    SignOut,
    /// Write in a room's chat
    Say { room: i64, text: String },
    /// The last messages of a room
    History { room: i64 },
    /// Go into a room's voice (leaves the one you are in)
    JoinVoice { room: i64 },
    LeaveVoice,
    /// Muted / deafened, so the others see it next to your name
    VoiceState { muted: bool, deafened: bool },
    /// Keep these settings in my account (they follow me to any PC)
    SaveSettings { settings: Settings },
    /// Make a voice room of my own (closes by itself once empty); I go in
    CreateRoom { name: String, limit: u8, locked: bool },
    /// Change my room: name, how many may join (0 any), locked to newcomers
    EditRoom { room: i64, name: Option<String>, limit: Option<u8>, locked: Option<bool> },
    /// Close my room: everyone in it leaves
    CloseRoom { room: i64 },
    Ping,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToPlayer {
    /// Answer to Hello
    Cafe { name: String, protocol: u32 },
    /// Signed in: your account, the session to resume with, and your settings
    /// (none yet for a new account)
    Welcome {
        me: User,
        session: String,
        #[serde(default)]
        settings: Option<Settings>,
    },
    Problem { problem: Problem },
    /// The rooms and who is in each one's voice (sent whole on every change)
    Rooms { rooms: Vec<Room> },
    /// Everyone signed in now, and their PCs
    People { people: Vec<Person> },
    Message { message: Message },
    History { room: i64, messages: Vec<Message> },
    /// The owner removed a message
    Deleted { room: i64, message: i64 },
    /// The owner emptied a room's chat
    Cleared { room: i64 },
    /// Connect to the box's voice server (`ws://<box>:<port>`) with this.
    /// `bitrate`: the voice quality the café chose (bits per second; 0 the app's own)
    Voice {
        room: i64,
        port: u16,
        token: String,
        #[serde(default)]
        bitrate: u32,
    },
    /// The room you made is ready (the app opens it)
    RoomMade { room: i64 },
    VoiceLeft,
    /// From the café owner, shown to everyone (or to one PC)
    Announcement { text: String },
    /// The owner removed you, or your account signed in on another PC
    SignedOut { reason: Problem },
    Pong,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    NameLength,
    NameLetters,
    PinShape,
    NameTaken,
    WrongNameOrPin,
    /// Too many wrong PINs: wait a minute
    TooManyTries,
    SessionOver,
    NotSignedIn,
    NoSuchRoom,
    MessageEmpty,
    MessageLong,
    /// The owner muted you in chat or voice
    Muted,
    Removed,
    ElsewhereSignedIn,
    OldApp,
    VoiceDown,
    Banned,
    /// That room is full
    RoomFull,
    /// That room's maker locked it
    RoomLocked,
    /// You already have a room open, or the café has as many as it allows
    TooManyRooms,
    /// The café does not let players make rooms
    RoomsOff,
    /// Only the room's maker may do that
    NotYourRoom,
}

/// A player's own settings, kept on the box (café PCs forget everything)
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "ar", "en", "de", "fr", "es", "ru", "zh-Hans"
    pub lang: String,
    /// The neighbour guard: 0 off, 1 normal, 2 strong
    pub guard: u8,
    pub push_to_talk: bool,
    /// The push-to-talk key, in zrzur-hotkey's code ("" none)
    pub ptt_key: String,
    /// 0..2, 1 as is
    pub mic_volume: f32,
    pub speaker_volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { lang: String::new(), guard: 1, push_to_talk: false, ptt_key: String::new(), mic_volume: 1.0, speaker_volume: 1.0 }
    }
}

impl Settings {
    /// Within bounds whatever a player sends
    pub fn clamped(mut self) -> Self {
        self.lang.truncate(10);
        self.guard = self.guard.min(2);
        self.ptt_key.truncate(60);
        self.mic_volume = if self.mic_volume.is_finite() { self.mic_volume.clamp(0.0, 2.0) } else { 1.0 };
        self.speaker_volume = if self.speaker_volume.is_finite() { self.speaker_volume.clamp(0.0, 2.0) } else { 1.0 };
        self
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct User {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Room {
    pub id: i64,
    pub name: String,
    /// People in this room's voice
    pub voice: Vec<Voice>,
    /// A room a player made (a voice room only; it closes once empty)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_by: Option<User>,
    /// Closed to newcomers by its maker
    #[serde(default)]
    pub locked: bool,
    /// How many may be in its voice (0: no limit)
    #[serde(default)]
    pub limit: u8,
    /// Linked with a Zrzur voice channel: people outside the café hear it
    #[serde(default)]
    pub linked: bool,
    /// People in the linked Zrzur channel now (their names there; kept for
    /// players older than `outside_people`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<String>,
    /// The same people, each with the voice identity they have in the café
    /// room (`outside_id`): each one is their own voice there
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside_people: Vec<OutsidePerson>,
}

/// Someone in a linked Zrzur channel, as the café room has them
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutsidePerson {
    /// Their voice identity in the café room
    pub id: String,
    pub name: String,
}

/// The voice identity a person from Zrzur has in the café room
pub fn outside_id(zrzur_identity: &str) -> String {
    format!("{BRIDGE_PERSON}{zrzur_identity}")
}

/// Whether a café voice identity is someone carried in from Zrzur (or the
/// bridge itself): their voices never go back to Zrzur
pub fn is_from_zrzur(identity: &str) -> bool {
    identity == BRIDGE_ID || identity.starts_with(BRIDGE_PERSON)
}

/// Longest room name; how many may be in a player's room
/// The voice identity the box uses to carry a linked Zrzur channel into a café room
pub const BRIDGE_ID: &str = "zrzur";
/// Before the Zrzur identity of each person the bridge carries into a café room
pub const BRIDGE_PERSON: &str = "zrzur-";
pub const ROOM_NAME_MAX: usize = 30;
pub const ROOM_LIMIT_MAX: u8 = 10;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Voice {
    pub user: User,
    pub muted: bool,
    pub deafened: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Person {
    pub user: User,
    pub pc: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Message {
    pub id: i64,
    pub room: i64,
    pub author: User,
    pub text: String,
    /// Unix seconds
    pub at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_any_script() {
        assert_eq!(check_name("  ماهر ").unwrap(), "ماهر");
        assert_eq!(check_name("Abu_Ali-2").unwrap(), "Abu_Ali-2");
        assert_eq!(check_name("a"), Err(Problem::NameLength));
        assert_eq!(check_name("x".repeat(21).as_str()), Err(Problem::NameLength));
        assert_eq!(check_name("bad<name>"), Err(Problem::NameLetters));
    }

    #[test]
    fn pins_are_digits() {
        assert!(check_pin("1234").is_ok());
        assert!(check_pin("12345678").is_ok());
        assert!(check_pin("123").is_err());
        assert!(check_pin("12a4").is_err());
        assert!(check_pin("١٢٣٤").is_err());
    }

    #[test]
    fn messages_are_tagged_json() {
        let m = ToBox::Say { room: 3, text: "هلا".into() };
        let s = serde_json::to_string(&m).unwrap();
        assert_eq!(s, r#"{"t":"say","room":3,"text":"هلا"}"#);
        assert_eq!(serde_json::from_str::<ToBox>(&s).unwrap(), m);
    }

    #[test]
    fn an_older_box_room_still_reads() {
        // a box from before player rooms sends rooms without the new fields
        let r: Room = serde_json::from_str(r#"{"id":1,"name":"Lobby","voice":[]}"#).unwrap();
        assert_eq!((r.made_by, r.locked, r.limit, r.linked), (None, false, 0, false));
        let v: ToPlayer = serde_json::from_str(r#"{"t":"voice","room":1,"port":7880,"token":"x"}"#).unwrap();
        assert!(matches!(v, ToPlayer::Voice { bitrate: 0, .. }));
    }
}
