//! Voice on the café's own network: the box runs a LiveKit server
//! (`livekit-server.exe` next to the box, Apache-2.0) that only listens on the
//! local network and never asks the internet for its address
//! (`use_external_ip: false`, no STUN). Each player sends their voice to it
//! once; it passes it on to the others in the room.
//!
//! The box makes the voice server's keys once and keeps them, and gives each
//! player a short token for one room.

use anyhow::{Context, Result};
use base64::Engine;
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::{Child, Command};

pub const VOICE_PORT: u16 = 7880;
pub const VOICE_TCP: u16 = 7881;
pub const UDP_FIRST: u16 = 50000;
pub const UDP_LAST: u16 = 50200;

#[derive(Clone)]
pub struct Keys {
    pub key: String,
    pub secret: String,
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The voice room's name for a box room
pub fn room_name(room: i64) -> String {
    format!("room-{room}")
}

pub fn identity(user: i64) -> String {
    format!("u{user}")
}

/// A LiveKit access token (JWT, HS256)
pub fn jwt(keys: &Keys, claims: serde_json::Value) -> String {
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let head = b64.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let body = b64.encode(claims.to_string());
    let mut mac = Hmac::<Sha256>::new_from_slice(keys.secret.as_bytes()).expect("any key length");
    mac.update(format!("{head}.{body}").as_bytes());
    let sig = b64.encode(mac.finalize().into_bytes());
    format!("{head}.{body}.{sig}")
}

/// A player's token for one room: six hours, may speak unless muted by the owner
pub fn player_token(keys: &Keys, room: i64, user: i64, name: &str, may_speak: bool) -> String {
    let t = now();
    jwt(
        keys,
        json!({
            "iss": keys.key,
            "sub": identity(user),
            "name": name,
            "nbf": t - 10,
            "exp": t + 6 * 3600,
            "video": {
                "room": room_name(room),
                "roomJoin": true,
                "canPublish": may_speak,
                "canPublishSources": ["microphone"],
                "canSubscribe": true,
                "canPublishData": false
            }
        }),
    )
}

/// The bridge's token for a room: it brings the voices from Zrzur in and
/// takes the café's out (identity `zrzur`)
/// A token for the voice bridge in a café room. `who`: None for the bridge's
/// ear (hears the café's players, says nothing), or a person from Zrzur
/// (their café identity and name), who speaks there with their own voice
pub fn bridge_token(keys: &Keys, room: i64, who: Option<(&str, &str)>) -> String {
    let t = now();
    let (sub, name, speak) = match who {
        Some((id, name)) => (id, name, true),
        None => (crate::bridge::IDENTITY, "Zrzur", false),
    };
    let sources: &[&str] = if speak { &["microphone"] } else { &[] };
    jwt(
        keys,
        json!({
            "iss": keys.key,
            "sub": sub,
            "name": name,
            "nbf": t - 10,
            "exp": t + 24 * 3600,
            "video": { "room": room_name(room), "roomJoin": true, "canPublish": speak,
                       "canPublishSources": sources, "canSubscribe": !speak, "canPublishData": false }
        }),
    )
}

fn admin_token(keys: &Keys, room: &str) -> String {
    let t = now();
    jwt(keys, json!({ "iss": keys.key, "nbf": t - 10, "exp": t + 60, "video": { "room": room, "roomAdmin": true } }))
}

/// The config file the voice server starts with. `ip`: the address players
/// reach the box at, when the box has several networks (else it offers all)
pub fn config(keys: &Keys, ip: Option<&str>) -> String {
    let node_ip = ip.map(|ip| format!("  node_ip: {ip}
")).unwrap_or_default();
    format!(
        "port: {VOICE_PORT}
bind_addresses:
  - 0.0.0.0
rtc:
  tcp_port: {VOICE_TCP}
  port_range_start: {UDP_FIRST}
  port_range_end: {UDP_LAST}
  # the café's network only: never ask the internet for our address
  use_external_ip: false
{node_ip}room:
  auto_create: true
  empty_timeout: 60
  max_participants: 100
logging:
  level: warn
keys:
  {}: {}
",
        keys.key, keys.secret
    )
}

/// The running voice server; stopped when dropped
pub struct Server {
    child: Option<Child>,
    keys: Keys,
    http: reqwest::Client,
    /// Tests: say it runs without a voice server (calls to it just fail)
    pretend: bool,
    /// How it was started, to start it again if it stops
    how: Option<Start>,
}

/// What the voice server was started with
#[derive(Clone)]
pub struct Start {
    pub binary: PathBuf,
    pub data: PathBuf,
    pub ip: Option<String>,
}

/// Where the voice server program is: next to the box, or where `--livekit` says
pub fn find_binary(given: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = given {
        return p.exists().then_some(p);
    }
    let exe = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "livekit-server.exe" } else { "livekit-server" };
    let p = exe.parent()?.join(name);
    p.exists().then_some(p)
}

async fn port_open() -> bool {
    tokio::net::TcpStream::connect(("127.0.0.1", VOICE_PORT)).await.is_ok()
}

/// Stop a process by its id (the voice server a crashed box left behind)
fn stop_pid(pid: u32) {
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    #[cfg(windows)]
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .creation_flags(0x0800_0000)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status();
}

/// Windows: the voice server ends with the box, however the box ends, by
/// putting it in a job that is closed when the box's process goes away
#[cfg(windows)]
fn bind_to_box(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};
    // SAFETY: plain Win32 calls; the job handle is kept open on purpose for the
    // box's whole life (the system closes it when the box ends)
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
        if !process.is_null() {
            if AssignProcessToJobObject(job, process) == 0 {
                log::warn!("could not tie the voice server to the box");
            }
            CloseHandle(process);
        }
    }
}

impl Server {
    pub async fn start(how: Start, keys: Keys) -> Result<Self> {
        let (binary, data) = (how.binary.as_path(), how.data.as_path());
        let conf = data.join("livekit.yaml");
        std::fs::write(&conf, config(&keys, how.ip.as_deref())).context("write the voice server's config")?;
        // a voice server left over from a box that did not end cleanly (power
        // cut, crash, killed) still holds the port: stop it first
        let pid_file = data.join("livekit.pid");
        if port_open().await {
            if let Some(pid) = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
                log::warn!("a voice server from before is still running (pid {pid}); stopping it");
                stop_pid(pid);
                for _ in 0..30 {
                    if !port_open().await {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
            if port_open().await {
                anyhow::bail!("port {VOICE_PORT} is used by another program: close it, then start the box again");
            }
        }
        let mut cmd = Command::new(binary);
        // its own log next to the box's data (kept short: started fresh each time)
        let err = std::fs::File::create(data.join("livekit.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
        cmd.arg("--config").arg(&conf).stdout(Stdio::null()).stderr(err).kill_on_drop(true);
        #[cfg(windows)]
        {
            // no console window of its own
            cmd.creation_flags(0x0800_0000);
        }
        let child = cmd.spawn().with_context(|| format!("start {}", binary.display()))?;
        if let Some(pid) = child.id() {
            let _ = std::fs::write(&pid_file, pid.to_string());
            #[cfg(windows)]
            bind_to_box(pid);
        }
        let server = Server { child: Some(child), keys, http: reqwest::Client::new(), pretend: false, how: Some(how.clone()) };
        // ready when its port answers
        for _ in 0..50 {
            if port_open().await {
                return Ok(server);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        anyhow::bail!("the voice server did not start")
    }

    /// Without a voice server (tests): tokens only
    pub fn none(keys: Keys) -> Self {
        Server { child: None, keys, http: reqwest::Client::new(), pretend: false, how: None }
    }

    /// Tests: a voice server that "runs" (tokens are handed out)
    pub fn pretend(keys: Keys) -> Self {
        Server { child: None, keys, http: reqwest::Client::new(), pretend: true, how: None }
    }

    pub fn running(&mut self) -> bool {
        match &mut self.child {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => self.pretend,
        }
    }

    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    /// A handle for calls made later from a task (the state's lock released)
    pub fn handle(&self) -> Server {
        Server { child: None, keys: self.keys.clone(), http: self.http.clone(), pretend: self.pretend, how: None }
    }

    /// Started for real, and stopped since (crashed, killed): how to start it again
    pub fn stopped(&mut self) -> Option<Start> {
        if self.child.is_some() && !self.running() {
            return self.how.clone();
        }
        None
    }

    async fn call(&self, method: &str, room: &str, body: serde_json::Value) -> Result<()> {
        let url = format!("http://127.0.0.1:{VOICE_PORT}/twirp/livekit.RoomService/{method}");
        let r = self.http.post(url).bearer_auth(admin_token(&self.keys, room)).json(&body).send().await?;
        if !r.status().is_success() {
            anyhow::bail!("{method}: {}", r.status());
        }
        Ok(())
    }

    /// The owner mutes (or lets speak again) someone in a room's voice
    pub async fn set_may_speak(&self, room: i64, user: i64, may: bool) -> Result<()> {
        let room = room_name(room);
        self.call(
            "UpdateParticipant",
            &room,
            json!({ "room": room, "identity": identity(user), "permission": { "canPublish": may, "canSubscribe": true, "canPublishSources": [2] } }),
        )
        .await
    }

    /// End a room's voice for everyone in it (a player's room that closed)
    pub async fn close_room(&self, room: i64) -> Result<()> {
        let room = room_name(room);
        self.call("DeleteRoom", &room, json!({ "room": room })).await
    }

    /// Take someone out of a room's voice
    pub async fn remove(&self, room: i64, user: i64) -> Result<()> {
        let room = room_name(room);
        self.call("RemoveParticipant", &room, json!({ "room": room, "identity": identity(user) })).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_signed_for_one_room() {
        let keys = Keys { key: "APIk".into(), secret: "s".repeat(32) };
        let t = player_token(&keys, 7, 3, "ماهر", true);
        let parts: Vec<&str> = t.split('.').collect();
        assert_eq!(parts.len(), 3);
        let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[1]).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["video"]["room"], "room-7");
        assert_eq!(v["sub"], "u3");
        assert_eq!(v["iss"], "APIk");
        // the signature checks out with the secret, and not with another
        let mut mac = Hmac::<Sha256>::new_from_slice(keys.secret.as_bytes()).unwrap();
        mac.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
        mac.verify_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[2]).unwrap()).unwrap();
        let mut other = Hmac::<Sha256>::new_from_slice(b"another").unwrap();
        other.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
        assert!(other.verify_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[2]).unwrap()).is_err());
    }

    #[test]
    fn the_voice_server_stays_on_the_local_network() {
        let c = config(&Keys { key: "k".into(), secret: "s".into() }, None);
        assert!(c.contains("use_external_ip: false"));
        assert!(!c.contains("stun"));
        assert!(!c.contains("node_ip"));
        let c = config(&Keys { key: "k".into(), secret: "s".into() }, Some("192.168.1.10"));
        assert!(c.contains("  node_ip: 192.168.1.10
"), "{c}");
    }
}
