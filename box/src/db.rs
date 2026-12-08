//! The box's memory: one SQLite file in its data folder. Accounts (name and
//! a hashed PIN), sessions, rooms, messages and the café's settings.

use anyhow::Result;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use zrzur_cafe_proto::{Message, Problem, User};

pub struct Db {
    conn: Connection,
}

/// Messages kept per room; older ones are dropped (a café chat, not an archive)
pub const KEEP_PER_ROOM: i64 = 500;
/// Messages sent to a player opening a room
pub const HISTORY: i64 = 50;

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn new_salt() -> SaltString {
    let bytes: [u8; 16] = rand::random();
    SaltString::encode_b64(&bytes).expect("16 bytes fit")
}

/// Who wrote a message that came from Zrzur: a negative id, the name there
/// One account as the owner screen lists it
#[derive(Debug, Clone, serde::Serialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub banned: bool,
    pub created: i64,
    pub last_seen: Option<i64>,
    pub messages: i64,
}

pub fn remote_author(name: &str) -> User {
    User { id: -1, name: format!("{name} · Zrzur") }
}

/// The owner screen's password, stored as an Argon2 hash
pub fn password_hash(password: &str) -> Result<String> {
    Ok(Argon2::default().hash_password(password.as_bytes(), &new_salt()).map_err(|e| anyhow::anyhow!("hash: {e}"))?.to_string())
}

pub fn password_ok(hash: &str, password: &str) -> bool {
    !hash.is_empty() && PasswordHash::new(hash).map(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok()).unwrap_or(false)
}

pub fn new_token() -> String {
    use base64::Engine;
    let bytes: [u8; 24] = rand::random();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from(Connection::open(path)?)
    }

    pub fn memory() -> Result<Self> {
        Self::from(Connection::open_in_memory()?)
    }

    fn from(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS users (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 pin TEXT NOT NULL,
                 banned INTEGER NOT NULL DEFAULT 0,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 token TEXT PRIMARY KEY,
                 user INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS rooms (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 position INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS messages (
                 id INTEGER PRIMARY KEY,
                 room INTEGER NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
                 -- a player of the café, or none for a message from Zrzur
                 user INTEGER REFERENCES users(id) ON DELETE CASCADE,
                 -- from Zrzur: the writer's name there
                 remote TEXT,
                 text TEXT NOT NULL,
                 at INTEGER NOT NULL
             );
             -- café messages waiting to go to the linked Zrzur channel
             CREATE TABLE IF NOT EXISTS outbox (
                 message INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
                 tries INTEGER NOT NULL DEFAULT 0
             );
             -- a café room and the Zrzur channel it is linked with
             CREATE TABLE IF NOT EXISTS links (
                 room INTEGER PRIMARY KEY REFERENCES rooms(id) ON DELETE CASCADE,
                 channel TEXT NOT NULL UNIQUE
             );
             CREATE INDEX IF NOT EXISTS messages_room ON messages(room, id);
             CREATE TABLE IF NOT EXISTS settings (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             -- the owner screen's activity list, so it outlives a restart
             CREATE TABLE IF NOT EXISTS activity (
                 id INTEGER PRIMARY KEY,
                 at INTEGER NOT NULL,
                 kind TEXT NOT NULL,
                 name TEXT NOT NULL,
                 pc TEXT NOT NULL,
                 detail TEXT NOT NULL
             );",
        )?;
        // later columns (an older box's file gets them on start)
        let has_settings: bool = conn.query_row("SELECT COUNT(*) > 0 FROM pragma_table_info('users') WHERE name = 'settings'", [], |r| r.get(0))?;
        if !has_settings {
            conn.execute_batch("ALTER TABLE users ADD COLUMN settings TEXT")?;
        }
        let has_seen: bool = conn.query_row("SELECT COUNT(*) > 0 FROM pragma_table_info('users') WHERE name = 'last_seen'", [], |r| r.get(0))?;
        if !has_seen {
            conn.execute_batch("ALTER TABLE users ADD COLUMN last_seen INTEGER")?;
        }
        let has_temp: bool = conn.query_row("SELECT COUNT(*) > 0 FROM pragma_table_info('rooms') WHERE name = 'temp'", [], |r| r.get(0))?;
        if !has_temp {
            conn.execute_batch("ALTER TABLE rooms ADD COLUMN temp INTEGER NOT NULL DEFAULT 0")?;
        }
        let has_voice_link: bool = conn.query_row("SELECT COUNT(*) > 0 FROM pragma_table_info('links') WHERE name = 'voice'", [], |r| r.get(0))?;
        if !has_voice_link {
            conn.execute_batch("ALTER TABLE links ADD COLUMN voice INTEGER NOT NULL DEFAULT 0")?;
        }
        // rooms players made live only while the box runs: gone after a restart
        conn.execute("DELETE FROM rooms WHERE temp = 1", [])?;
        let db = Db { conn };
        if db.rooms()?.is_empty() {
            for (i, name) in ["الصالة · Lobby", "فريق 1 · Team 1", "فريق 2 · Team 2"].iter().enumerate() {
                db.conn.execute("INSERT INTO rooms (name, position) VALUES (?1, ?2)", params![name, i as i64])?;
            }
        }
        Ok(db)
    }

    // ---------- settings ----------

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![key, value],
        )?;
        Ok(())
    }

    /// A setting made once and kept (a secret, for example)
    pub fn setting_or(&self, key: &str, make: impl FnOnce() -> String) -> Result<String> {
        if let Some(v) = self.setting(key)? {
            return Ok(v);
        }
        let v = make();
        self.set_setting(key, &v)?;
        Ok(v)
    }

    // ---------- accounts ----------

    pub fn register(&self, name: &str, pin: &str) -> Result<std::result::Result<User, Problem>> {
        let name = match zrzur_cafe_proto::check_name(name) {
            Ok(n) => n,
            Err(p) => return Ok(Err(p)),
        };
        if let Err(p) = zrzur_cafe_proto::check_pin(pin) {
            return Ok(Err(p));
        }
        let taken: bool = self.conn.query_row("SELECT COUNT(*) > 0 FROM users WHERE name = ?1", [&name], |r| r.get(0))?;
        if taken {
            return Ok(Err(Problem::NameTaken));
        }
        let salt = new_salt();
        let hash = Argon2::default()
            .hash_password(pin.as_bytes(), &salt)
            .map_err(|e| anyhow::anyhow!("hash: {e}"))?
            .to_string();
        self.conn.execute("INSERT INTO users (name, pin, created) VALUES (?1, ?2, ?3)", params![name, hash, now()])?;
        Ok(Ok(User { id: self.conn.last_insert_rowid(), name }))
    }

    pub fn sign_in(&self, name: &str, pin: &str) -> Result<std::result::Result<User, Problem>> {
        let row: Option<(i64, String, String, bool)> = self
            .conn
            .query_row("SELECT id, name, pin, banned FROM users WHERE name = ?1", [name.trim()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        let Some((id, name, hash, banned)) = row else {
            return Ok(Err(Problem::WrongNameOrPin));
        };
        let ok = PasswordHash::new(&hash).map(|h| Argon2::default().verify_password(pin.as_bytes(), &h).is_ok()).unwrap_or(false);
        if !ok {
            return Ok(Err(Problem::WrongNameOrPin));
        }
        if banned {
            return Ok(Err(Problem::Banned));
        }
        Ok(Ok(User { id, name }))
    }

    pub fn user(&self, id: i64) -> Result<Option<(User, bool)>> {
        Ok(self
            .conn
            .query_row("SELECT id, name, banned FROM users WHERE id = ?1", [id], |r| {
                Ok((User { id: r.get(0)?, name: r.get(1)? }, r.get(2)?))
            })
            .optional()?)
    }

    pub fn users(&self) -> Result<Vec<(User, bool)>> {
        let mut st = self.conn.prepare("SELECT id, name, banned FROM users ORDER BY name")?;
        let rows = st.query_map([], |r| Ok((User { id: r.get(0)?, name: r.get(1)? }, r.get(2)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Every account for the owner screen, by name
    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut st = self.conn.prepare(
            "SELECT u.id, u.name, u.banned, u.created, u.last_seen, (SELECT COUNT(*) FROM messages m WHERE m.user = u.id)
             FROM users u ORDER BY u.name",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Account { id: r.get(0)?, name: r.get(1)?, banned: r.get(2)?, created: r.get(3)?, last_seen: r.get(4)?, messages: r.get(5)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The account was used now (signed in, or came back)
    pub fn seen(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE users SET last_seen = ?2 WHERE id = ?1", params![id, now()])?;
        Ok(())
    }

    pub fn set_banned(&self, id: i64, banned: bool) -> Result<()> {
        self.conn.execute("UPDATE users SET banned = ?2 WHERE id = ?1", params![id, banned])?;
        if banned {
            self.conn.execute("DELETE FROM sessions WHERE user = ?1", [id])?;
        }
        Ok(())
    }

    /// Forget an account and everything it wrote
    pub fn delete_user(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM users WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The owner sets a new PIN for someone who forgot theirs
    pub fn reset_pin(&self, id: i64, pin: &str) -> Result<std::result::Result<(), Problem>> {
        if let Err(p) = zrzur_cafe_proto::check_pin(pin) {
            return Ok(Err(p));
        }
        let salt = new_salt();
        let hash = Argon2::default()
            .hash_password(pin.as_bytes(), &salt)
            .map_err(|e| anyhow::anyhow!("hash: {e}"))?
            .to_string();
        self.conn.execute("UPDATE users SET pin = ?2 WHERE id = ?1", params![id, hash])?;
        self.conn.execute("DELETE FROM sessions WHERE user = ?1", [id])?;
        Ok(Ok(()))
    }

    /// A player's own settings (none until they save some)
    pub fn settings(&self, user: i64) -> Result<Option<zrzur_cafe_proto::Settings>> {
        let raw: Option<String> = self.conn.query_row("SELECT settings FROM users WHERE id = ?1", [user], |r| r.get(0)).optional()?.flatten();
        Ok(raw.and_then(|r| serde_json::from_str(&r).ok()))
    }

    pub fn save_settings(&self, user: i64, s: &zrzur_cafe_proto::Settings) -> Result<()> {
        self.conn.execute("UPDATE users SET settings = ?2 WHERE id = ?1", params![user, serde_json::to_string(&s.clone().clamped())?])?;
        Ok(())
    }

    // ---------- sessions ----------

    pub fn new_session(&self, user: i64) -> Result<String> {
        let token = new_token();
        self.conn.execute("INSERT INTO sessions (token, user, created) VALUES (?1, ?2, ?3)", params![token, user, now()])?;
        Ok(token)
    }

    /// Sessions last a day: a café seat changes hands
    pub fn session(&self, token: &str) -> Result<Option<User>> {
        self.conn.execute("DELETE FROM sessions WHERE created < ?1", [now() - 24 * 3600])?;
        let id: Option<i64> = self.conn.query_row("SELECT user FROM sessions WHERE token = ?1", [token], |r| r.get(0)).optional()?;
        match id {
            Some(id) => Ok(self.user(id)?.filter(|(_, banned)| !banned).map(|(u, _)| u)),
            None => Ok(None),
        }
    }

    pub fn end_session(&self, token: &str) -> Result<()> {
        self.conn.execute("DELETE FROM sessions WHERE token = ?1", [token])?;
        Ok(())
    }

    // ---------- rooms ----------

    pub fn rooms(&self) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare("SELECT id, name FROM rooms ORDER BY position, id")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn room_exists(&self, id: i64) -> Result<bool> {
        Ok(self.conn.query_row("SELECT COUNT(*) > 0 FROM rooms WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn add_room(&self, name: &str) -> Result<i64> {
        let pos: i64 = self.conn.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM rooms WHERE temp = 0", [], |r| r.get(0))?;
        self.conn.execute("INSERT INTO rooms (name, position) VALUES (?1, ?2)", params![name.trim(), pos])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// A room a player made: after the café's own rooms, deleted with its chat
    /// when it closes (and at the next start)
    pub fn add_temp_room(&self, name: &str) -> Result<i64> {
        self.conn.execute("INSERT INTO rooms (name, position, temp) VALUES (?1, 1000000000, 1)", params![name.trim()])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_room(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute("UPDATE rooms SET name = ?2 WHERE id = ?1", params![id, name.trim()])?;
        Ok(())
    }

    pub fn delete_room(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM rooms WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---------- messages ----------

    pub fn add_message(&self, room: i64, author: &User, text: &str) -> Result<Message> {
        let at = now();
        self.conn.execute("INSERT INTO messages (room, user, text, at) VALUES (?1, ?2, ?3, ?4)", params![room, author.id, text, at])?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "DELETE FROM messages WHERE room = ?1 AND id <= (SELECT id FROM messages WHERE room = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
            params![room, KEEP_PER_ROOM],
        )?;
        Ok(Message { id, room, author: author.clone(), text: text.to_string(), at })
    }

    /// A message from the linked Zrzur channel (`name` is its writer there)
    pub fn add_remote_message(&self, room: i64, name: &str, text: &str) -> Result<Message> {
        let at = now();
        self.conn.execute("INSERT INTO messages (room, remote, text, at) VALUES (?1, ?2, ?3, ?4)", params![room, name, text, at])?;
        let id = self.conn.last_insert_rowid();
        Ok(Message { id, room, author: remote_author(name), text: text.to_string(), at })
    }

    /// The last messages of a room, oldest first
    pub fn history(&self, room: i64) -> Result<Vec<Message>> {
        let mut st = self.conn.prepare(
            "SELECT m.id, m.room, u.id, u.name, m.remote, m.text, m.at FROM messages m LEFT JOIN users u ON u.id = m.user
             WHERE m.room = ?1 ORDER BY m.id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![room, HISTORY], |r| {
            let uid: Option<i64> = r.get(2)?;
            let author = match uid {
                Some(id) => User { id, name: r.get(3)? },
                None => remote_author(&r.get::<_, Option<String>>(4)?.unwrap_or_default()),
            };
            Ok(Message { id: r.get(0)?, room: r.get(1)?, author, text: r.get(5)?, at: r.get(6)? })
        })?;
        let mut v: Vec<Message> = rows.collect::<std::result::Result<_, _>>()?;
        v.reverse();
        Ok(v)
    }

    /// The owner removes one message; its room (to tell the players)
    pub fn delete_message(&self, id: i64) -> Result<Option<i64>> {
        let room: Option<i64> = self.conn.query_row("SELECT room FROM messages WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        self.conn.execute("DELETE FROM messages WHERE id = ?1", [id])?;
        Ok(room)
    }

    /// The owner empties a room's chat
    pub fn clear_room(&self, room: i64) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM messages WHERE room = ?1", [room])?)
    }

    /// Messages written since a moment (the owner screen's "today")
    pub fn messages_since(&self, at: i64) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM messages WHERE at >= ?1", [at], |r| r.get(0))?)
    }

    /// Messages kept per room: (room, count)
    pub fn message_counts(&self) -> Result<Vec<(i64, i64)>> {
        let mut st = self.conn.prepare("SELECT room, COUNT(*) FROM messages GROUP BY room")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Delete all messages older than `days` (the owner's retention setting)
    pub fn drop_older_than(&self, days: i64) -> Result<usize> {
        // the activity list names people too: it goes with the messages
        self.conn.execute("DELETE FROM activity WHERE at < ?1", [now() - days * 86400])?;
        Ok(self.conn.execute("DELETE FROM messages WHERE at < ?1", [now() - days * 86400])?)
    }

    // ---------- the owner's activity list ----------

    /// Keep one line; only the newest `keep` lines stay
    pub fn add_activity(&self, a: &crate::hub::Activity, keep: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO activity (at, kind, name, pc, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![a.at, a.kind, a.name, a.pc, a.detail],
        )?;
        self.conn.execute("DELETE FROM activity WHERE id <= (SELECT MAX(id) FROM activity) - ?1", [keep])?;
        Ok(())
    }

    /// The newest `limit` lines, oldest first
    pub fn activity(&self, limit: i64) -> Result<Vec<crate::hub::Activity>> {
        let mut st = self.conn.prepare("SELECT at, kind, name, pc, detail FROM (SELECT * FROM activity ORDER BY id DESC LIMIT ?1) ORDER BY id")?;
        let rows = st.query_map([limit], |r| {
            Ok(crate::hub::Activity { at: r.get(0)?, kind: r.get(1)?, name: r.get(2)?, pc: r.get(3)?, detail: r.get(4)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // ---------- the link with a Zrzur server ----------

    /// Café rooms linked with Zrzur channels: (room, channel)
    pub fn links(&self) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare("SELECT room, channel FROM links ORDER BY room")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Link a room with a channel ("" unlinks it). A channel links one room
    /// only: linking it again moves it.
    pub fn set_link(&self, room: i64, channel: &str) -> Result<()> {
        let channel = channel.trim();
        self.conn.execute("DELETE FROM links WHERE room = ?1 OR channel = ?2", params![room, channel])?;
        if !channel.is_empty() {
            self.conn.execute("INSERT INTO links (room, channel) VALUES (?1, ?2)", params![room, channel])?;
        }
        Ok(())
    }

    /// Also carry the room's voice to its channel (a Zrzur voice channel)
    pub fn set_link_voice(&self, room: i64, on: bool) -> Result<bool> {
        Ok(self.conn.execute("UPDATE links SET voice = ?2 WHERE room = ?1", params![room, on as i64])? > 0)
    }

    /// Rooms whose voice goes to Zrzur: (room, channel)
    pub fn voice_links(&self) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare("SELECT room, channel FROM links WHERE voice = 1 ORDER BY room")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn room_of_channel(&self, channel: &str) -> Result<Option<i64>> {
        Ok(self.conn.query_row("SELECT room FROM links WHERE channel = ?1", [channel], |r| r.get(0)).optional()?)
    }

    /// Put a café player's message in the outbox if its room is linked.
    /// Messages from Zrzur never go back. True if queued.
    pub fn queue_out(&self, m: &Message) -> Result<bool> {
        if m.author.id <= 0 {
            return Ok(false);
        }
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO outbox (message) SELECT ?1 WHERE EXISTS (SELECT 1 FROM links WHERE room = ?2)",
            params![m.id, m.room],
        )?;
        Ok(n > 0)
    }

    /// The oldest waiting messages: (message id, channel, writer's name, text)
    pub fn outbox(&self, limit: i64) -> Result<Vec<(i64, String, String, String)>> {
        let mut st = self.conn.prepare(
            "SELECT m.id, l.channel, u.name, m.text FROM outbox o
             JOIN messages m ON m.id = o.message
             JOIN links l ON l.room = m.room
             JOIN users u ON u.id = m.user
             ORDER BY m.id LIMIT ?1",
        )?;
        let rows = st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn outbox_len(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM outbox o JOIN messages m ON m.id = o.message JOIN links l ON l.room = m.room",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn sent(&self, message: i64) -> Result<()> {
        self.conn.execute("DELETE FROM outbox WHERE message = ?1", [message])?;
        Ok(())
    }

    /// Zrzur refused it: after 5 refusals it is dropped
    pub fn failed(&self, message: i64) -> Result<()> {
        self.conn.execute("UPDATE outbox SET tries = tries + 1 WHERE message = ?1", [message])?;
        self.conn.execute("DELETE FROM outbox WHERE message = ?1 AND tries >= 5", [message])?;
        Ok(())
    }

    /// Count internet bytes used today; returns today's total
    pub fn add_net(&self, bytes: u64) -> Result<u64> {
        let key = format!("net:{}", now() / 86400);
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + ?2",
            params![key, bytes as i64],
        )?;
        self.conn.execute("DELETE FROM settings WHERE key LIKE 'net:%' AND key < ?1", [format!("net:{}", now() / 86400 - 31)])?;
        self.net_today()
    }

    pub fn net_today(&self) -> Result<u64> {
        let key = format!("net:{}", now() / 86400);
        let v: Option<String> = self.conn.query_row("SELECT CAST(value AS TEXT) FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| v.parse().ok()).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_by_name_and_pin() {
        let db = Db::memory().unwrap();
        let u = db.register("Abu Ali", "1234").unwrap().unwrap();
        assert_eq!(db.register("abu ali", "9999").unwrap(), Err(Problem::NameTaken));
        assert_eq!(db.register("x", "1234").unwrap(), Err(Problem::NameLength));
        assert_eq!(db.register("Sami", "12").unwrap(), Err(Problem::PinShape));
        assert_eq!(db.sign_in("ABU ALI", "1234").unwrap().unwrap(), u);
        assert_eq!(db.sign_in("Abu Ali", "1235").unwrap(), Err(Problem::WrongNameOrPin));
        assert_eq!(db.sign_in("Nobody", "1234").unwrap(), Err(Problem::WrongNameOrPin));
        db.set_banned(u.id, true).unwrap();
        assert_eq!(db.sign_in("Abu Ali", "1234").unwrap(), Err(Problem::Banned));
    }

    #[test]
    fn player_rooms_come_last_and_do_not_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("zrzur-cafe-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rooms.db");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let t = db.add_temp_room("Sami & Lina").unwrap();
            let c = db.add_room("Team 3").unwrap();
            let ids: Vec<i64> = db.rooms().unwrap().into_iter().map(|(id, _)| id).collect();
            assert_eq!(ids.last(), Some(&t));
            assert!(ids.iter().position(|i| *i == c) < ids.iter().position(|i| *i == t));
        }
        let db = Db::open(&path).unwrap();
        assert!(db.rooms().unwrap().iter().all(|(_, n)| n != "Sami & Lina"));
        assert!(db.rooms().unwrap().iter().any(|(_, n)| n == "Team 3"));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn activity_is_kept_and_trimmed() {
        let db = Db::memory().unwrap();
        for i in 0..5 {
            let a = crate::hub::Activity { at: i, kind: "signin".into(), name: format!("P{i}"), pc: "PC-01".into(), detail: String::new() };
            db.add_activity(&a, 3).unwrap();
        }
        let names: Vec<_> = db.activity(10).unwrap().into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["P2", "P3", "P4"]);
        assert_eq!(db.activity(2).unwrap().iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["P3", "P4"]);
    }

    #[test]
    fn pins_are_never_stored_plain() {
        let db = Db::memory().unwrap();
        db.register("Sami", "4321").unwrap().unwrap();
        let stored: String = db.conn.query_row("SELECT pin FROM users", [], |r| r.get(0)).unwrap();
        assert!(stored.starts_with("$argon2"));
        assert!(!stored.contains("4321"));
    }

    #[test]
    fn settings_follow_the_account() {
        let db = Db::memory().unwrap();
        let u = db.register("Tarek", "2468").unwrap().unwrap();
        assert_eq!(db.settings(u.id).unwrap(), None);
        let s = zrzur_cafe_proto::Settings { lang: "fr".into(), guard: 9, push_to_talk: true, ptt_key: "k:57".into(), mic_volume: 7.0, speaker_volume: 0.5 };
        db.save_settings(u.id, &s).unwrap();
        let back = db.settings(u.id).unwrap().unwrap();
        assert_eq!(back.lang, "fr");
        assert_eq!(back.guard, 2, "kept in bounds");
        assert_eq!(back.mic_volume, 2.0);
        assert!(back.push_to_talk);
    }

    #[test]
    fn linked_rooms_queue_for_zrzur() {
        let db = Db::memory().unwrap();
        let (r1, r2) = { let r = db.rooms().unwrap(); (r[0].0, r[1].0) };
        let u = db.register("Fadi", "1357").unwrap().unwrap();
        db.set_link(r1, "01CHANNEL").unwrap();
        let m = db.add_message(r1, &u, "from the café").unwrap();
        assert!(db.queue_out(&m).unwrap());
        let other = db.add_message(r2, &u, "not linked").unwrap();
        assert!(!db.queue_out(&other).unwrap());
        let out = db.outbox(10).unwrap();
        assert_eq!(out, vec![(m.id, "01CHANNEL".to_string(), "Fadi".to_string(), "from the café".to_string())]);
        assert_eq!(db.room_of_channel("01CHANNEL").unwrap(), Some(r1));
        // a message from Zrzur shows its writer's name and is never sent back
        let remote = db.add_remote_message(r1, "Maher", "hi café").unwrap();
        assert!(remote.author.id < 0);
        db.queue_out(&remote).unwrap();
        assert_eq!(db.outbox_len().unwrap(), 1);
        let h = db.history(r1).unwrap();
        assert_eq!(h.last().unwrap().author.name, "Maher · Zrzur");
        db.sent(m.id).unwrap();
        assert_eq!(db.outbox_len().unwrap(), 0);
        // linking the channel to another room moves it
        db.set_link(r2, "01CHANNEL").unwrap();
        assert_eq!(db.room_of_channel("01CHANNEL").unwrap(), Some(r2));
        assert_eq!(db.links().unwrap().len(), 1);
    }

    #[test]
    fn internet_is_counted_per_day() {
        let db = Db::memory().unwrap();
        assert_eq!(db.net_today().unwrap(), 0);
        db.add_net(1000).unwrap();
        assert_eq!(db.add_net(500).unwrap(), 1500);
        assert_eq!(db.net_today().unwrap(), 1500);
    }

    #[test]
    fn sessions_resume_and_end() {
        let db = Db::memory().unwrap();
        let u = db.register("Lina", "0000").unwrap().unwrap();
        let t = db.new_session(u.id).unwrap();
        assert_eq!(db.session(&t).unwrap(), Some(u.clone()));
        db.end_session(&t).unwrap();
        assert_eq!(db.session(&t).unwrap(), None);
        let t = db.new_session(u.id).unwrap();
        db.reset_pin(u.id, "5555").unwrap().unwrap();
        assert_eq!(db.session(&t).unwrap(), None, "a new PIN ends old sessions");
        assert!(db.sign_in("Lina", "5555").unwrap().is_ok());
    }

    #[test]
    fn rooms_start_with_three_and_keep_messages() {
        let db = Db::memory().unwrap();
        let rooms = db.rooms().unwrap();
        assert_eq!(rooms.len(), 3);
        let u = db.register("Omar", "1111").unwrap().unwrap();
        let r = rooms[0].0;
        for i in 0..(KEEP_PER_ROOM + 10) {
            db.add_message(r, &u, &format!("m{i}")).unwrap();
        }
        let n: i64 = db.conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap();
        assert_eq!(n, KEEP_PER_ROOM);
        let h = db.history(r).unwrap();
        assert_eq!(h.len() as i64, HISTORY);
        assert_eq!(h.last().unwrap().text, format!("m{}", KEEP_PER_ROOM + 9));
        db.delete_user(u.id).unwrap();
        assert!(db.history(r).unwrap().is_empty(), "deleting an account deletes what it wrote");
    }
}
