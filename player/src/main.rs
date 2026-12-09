//! Zrzur Café player: finds the café box on the café's network, signs in with
//! a name and PIN, and gives chat and voice with everyone in the café.
//! Nothing is kept on this PC (cafés wipe their PCs at every restart): the
//! account, the rooms and the messages live on the box.
//!
//! `zrzur-cafe [--box <address>] [--pc <name>] [--lang ar|en|de|fr|es|ru|zh-Hans]`

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod memory;
mod net;
mod voice;
mod words;

use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use words::Lang;
use zrzur_cafe_proto::{self as proto, Message, Person, Problem, Room, Settings, ToBox, ToPlayer, User};
use zrzur_hotkey::{Combo, Input};

slint::include_modules!();

/// Messages kept per room on screen
const KEEP: usize = 200;

/// Look for boxes only while none is chosen (no packets on the network after)
static LOOKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

enum Cmd {
    Lang(i32),
    Found(Vec<net::Found>),
    PickBox(usize),
    ConnectTo(String),
    Connected(u64, anyhow::Result<mpsc::UnboundedSender<ToBox>>),
    Net(u64, net::Event),
    Retry(u64),
    Sign(String, String, i32),
    Select(i64),
    Join(i64),
    Leave,
    Mute,
    Deafen,
    Send(String),
    SignOut,
    Dismiss,
    OtherCafe,
    CallReady(u64, anyhow::Result<voice::Call>),
    Call(voice::CallEvent),
    SetGuard(i32),
    SetPtt(bool),
    ChooseKey,
    Bound(Combo),
    SetMic(f32),
    SetSpeaker(f32),
    /// Twice a second: the guard's learned level for the settings
    Tick,
    /// Show a room's call instead of its chat
    OpenVoice(i64),
    Search(String),
    SetInput(i32),
    SetOutput(i32),
    MicTest,
    TestSound,
    SettingsOpen(bool),
    /// Make a room of my own: name, how many may join (0 any), locked
    NewRoom(String, i32, bool),
    /// My room: locked to newcomers or open again
    LockRoom(bool),
    /// My room: how many may join (0 any)
    RoomLimit(i32),
    /// Close my room
    CloseRoom,
}

struct Args {
    addr: Option<String>,
    pc: String,
    lang: Lang,
    /// more than one window on this PC (tests)
    multi: bool,
}

/// `player.conf` next to the program, written by the installer for a whole
/// café at once: `box=192.168.1.10`, `pc=PC-07`, `lang=ar` (one per line,
/// `#` starts a note). The command line wins over it.
fn read_conf(text: &str, a: &mut Args) {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        match k.trim() {
            "box" => a.addr = Some(v.to_string()),
            "pc" => a.pc = v.chars().take(40).collect(),
            "lang" => {
                if let Some(l) = Lang::from_code(v) {
                    a.lang = l;
                }
            }
            _ => {}
        }
    }
}

fn args() -> Args {
    let mut a = Args {
        addr: None,
        pc: std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "PC".into()),
        lang: Lang::system(),
        multi: false,
    };
    if let Some(text) = std::env::current_exe().ok().and_then(|e| std::fs::read_to_string(e.with_file_name("player.conf")).ok()) {
        read_conf(&text, &mut a);
    }
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--box" => a.addr = it.next(),
            "--pc" => a.pc = it.next().unwrap_or(a.pc),
            "--lang" => {
                a.lang = it.next().as_deref().and_then(Lang::from_code).unwrap_or(Lang::Ar);
            }
            "--multi" => a.multi = true,
            "--version" => {
                println!("zrzur-cafe {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            _ => {}
        }
    }
    a
}

/// One window per person on a PC: starting it again (the shortcut, while it
/// already started with Windows) brings the open one to the front
#[cfg(windows)]
fn already_open() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, BOOL, ERROR_ALREADY_EXISTS, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, SetForegroundWindow, ShowWindow, SW_RESTORE};
    // the open window: its title ends with "Zrzur Café" (the café's name may come first)
    unsafe extern "system" fn found(w: HWND, out: LPARAM) -> BOOL {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
        if n > 0 && String::from_utf16_lossy(&buf[..n as usize]).ends_with("Zrzur Café") {
            *(out as *mut HWND) = w;
            return 0;
        }
        1
    }
    let name: Vec<u16> = "Local\\ZrzurCafePlayer\0".encode_utf16().collect();
    // SAFETY: plain Win32 calls with NUL-ended strings; the mutex is kept for
    // the program's whole life on purpose
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if m.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        let mut w: HWND = std::ptr::null_mut();
        EnumWindows(Some(found), &mut w as *mut HWND as LPARAM);
        if !w.is_null() {
            ShowWindow(w, SW_RESTORE);
            SetForegroundWindow(w);
        }
    }
    true
}

#[cfg(not(windows))]
fn already_open() -> bool {
    false
}

/// ١٢٣٤ and ۱۲۳۴ (Arabic and Persian keyboards) are 1234
fn western_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            c => c,
        })
        .collect()
}

/// A person's colour: the Zrzur app's role colours (light, so the dark
/// controller face reads on them)
fn tint(id: i64) -> Color {
    const P: [u32; 9] = [0xFF7AA8, 0xF3B96B, 0x55DCC8, 0xA99BFF, 0x64A9FF, 0xFFB0CB, 0xF7985E, 0x9BE07A, 0xE58BF0];
    let c = P[(id.unsigned_abs() as usize) % P.len()];
    Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn clock(at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(at, 0).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

struct App {
    ui: slint::Weak<AppWindow>,
    tx: mpsc::UnboundedSender<Cmd>,
    lang: Lang,
    pc: String,
    stage: i32,
    found: Vec<net::Found>,
    tried_auto: bool,
    addr: Option<String>,
    conn: Option<mpsc::UnboundedSender<ToBox>>,
    generation: u64,
    cafe: String,
    me: Option<User>,
    session: Option<String>,
    rooms: Vec<Room>,
    people: Vec<Person>,
    selected: Option<i64>,
    messages: HashMap<i64, Vec<Message>>,
    note: String,
    note_bad: bool,
    busy: bool,
    reconnecting: bool,
    announcement: String,
    voice_room: Option<i64>,
    call: Option<voice::Call>,
    call_generation: u64,
    muted: bool,
    deafened: bool,
    speakers: HashSet<String>,
    shared: Arc<audio::Shared>,
    settings: Settings,
    /// Choosing the push-to-talk key: the next key pressed anywhere is it
    binding: Arc<std::sync::atomic::AtomicBool>,
    ptt_combo: Arc<parking_lot::Mutex<Option<Combo>>>,
    /// Your voice's level as the neighbour guard learned it (whole dB)
    own_level: Option<i32>,
    /// The window's sliders take the settings' volumes (after sign-in)
    volumes_dirty: bool,
    /// The open room shows its call (not its chat)
    view_voice: bool,
    /// The café's voice quality (from the box), bits per second
    bitrate: u32,
    /// Rooms with messages not seen yet
    unread: HashSet<i64>,
    search: String,
    /// The microphone and speakers chosen on this PC ("" the system's);
    /// not kept on the box: the next PC has other devices
    input: String,
    output: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
    /// Checking the microphone outside a call: its own engine
    mic_test: Option<(audio::Engine, mpsc::Receiver<Vec<i16>>)>,
    mic_testing: bool,
}

impl App {
    /// Put the settings to work: the guard, push to talk, the volumes, the language
    fn apply_settings(&mut self) {
        let s = &self.settings;
        self.shared.guard.store(s.guard.min(2), Ordering::Relaxed);
        self.shared.ptt_mode.store(s.push_to_talk, Ordering::Relaxed);
        self.shared.set_volumes(s.mic_volume, s.speaker_volume);
        // push to talk: the input gate is off (the key decides), as in Zrzur Voice
        self.shared.gate.store(!s.push_to_talk, Ordering::Relaxed);
        *self.ptt_combo.lock() = Combo::from_code(&s.ptt_key);
        if let Some(l) = Lang::from_code(&s.lang) {
            self.lang = l;
        }
        self.start_keys();
    }

    fn save_settings(&self) {
        if self.me.is_some() {
            self.send(ToBox::SaveSettings { settings: self.settings.clone() });
        }
    }

    /// Listen to keys anywhere only for push to talk or while choosing its key
    fn start_keys(&mut self) {
        let binding = self.binding.load(Ordering::Relaxed);
        if !self.settings.push_to_talk && !binding {
            zrzur_hotkey::stop();
            self.shared.ptt_open.store(false, Ordering::Relaxed);
            return;
        }
        let combo = *self.ptt_combo.lock();
        zrzur_hotkey::mouse(binding || combo.is_some_and(|c| c.inputs().any(|i| matches!(i, Input::Mouse(_)))));
        zrzur_hotkey::gamepad(binding || combo.is_some_and(|c| c.uses_pad()));
        let (tx, shared, keys, binding) = (self.tx.clone(), self.shared.clone(), self.ptt_combo.clone(), self.binding.clone());
        let held: Arc<parking_lot::Mutex<HashSet<Input>>> = Arc::default();
        let picked: Arc<parking_lot::Mutex<Vec<Input>>> = Arc::default();
        let r = zrzur_hotkey::listen(move |input, down| {
            let mut held = held.lock();
            if down {
                held.insert(input);
            } else {
                held.remove(&input);
            }
            if binding.load(Ordering::Relaxed) {
                let mut picked = picked.lock();
                if down {
                    if !picked.contains(&input) {
                        picked.push(input);
                    }
                } else if let Some(c) = Combo::from_inputs(&picked) {
                    picked.clear();
                    binding.store(false, Ordering::Relaxed);
                    let _ = tx.send(Cmd::Bound(c));
                }
                return;
            }
            if let Some(c) = keys.lock().filter(|c| c.uses(input)) {
                shared.ptt_open.store(c.held(&held), Ordering::Relaxed);
            }
        });
        if let Err(e) = r {
            log::warn!("push to talk: {e}");
        }
    }

    fn send(&self, m: ToBox) {
        if let Some(c) = &self.conn {
            let _ = c.send(m);
        }
    }

    fn set_note(&mut self, text: String, bad: bool) {
        self.note = text;
        self.note_bad = bad;
    }

    fn connect(&mut self, addr: String) {
        self.generation += 1;
        let generation = self.generation;
        self.addr = Some(addr.clone());
        self.conn = None;
        let (tx, pc) = (self.tx.clone(), self.pc.clone());
        tokio::spawn(async move {
            let (etx, mut erx) = mpsc::unbounded_channel();
            let r = net::connect(&addr, pc, etx).await;
            let ok = r.is_ok();
            let _ = tx.send(Cmd::Connected(generation, r));
            if ok {
                while let Some(e) = erx.recv().await {
                    if tx.send(Cmd::Net(generation, e)).is_err() {
                        break;
                    }
                }
            }
        });
    }

    /// The open room, when I made it
    fn my_room(&self) -> Option<i64> {
        let me = self.me.as_ref()?.id;
        let r = self.rooms.iter().find(|r| Some(r.id) == self.selected)?;
        (r.made_by.as_ref()?.id == me).then_some(r.id)
    }

    fn end_call(&mut self) {
        if self.call.take().is_some() {
            memory::trim();
        }
        self.call_generation += 1;
        self.voice_room = None;
        self.speakers.clear();
        if self.mic_testing && self.mic_test.is_none() {
            self.stop_mic_test();
        }
    }

    fn devices(&self) -> voice::Devices {
        voice::Devices { input: self.input.clone(), output: self.output.clone() }
    }

    fn start_mic_test(&mut self) {
        self.mic_testing = true;
        // in a call its microphone is already open: only hear yourself
        if self.call.is_none() {
            let (ftx, frx) = mpsc::channel(8);
            let engine = audio::start(self.shared.clone(), self.input.clone(), self.output.clone(), ftx);
            self.mic_test = Some((engine, frx));
        }
        self.shared.set_loopback(true);
    }

    fn stop_mic_test(&mut self) {
        self.mic_testing = false;
        self.shared.set_loopback(false);
        if self.mic_test.take().is_some() {
            memory::trim();
        }
    }

    /// The chosen devices, now: in the call and in the microphone check
    fn devices_changed(&mut self) {
        let d = self.devices();
        if let Some(c) = self.call.as_mut() {
            c.set_devices(d);
        }
        if self.mic_test.is_some() {
            self.mic_test = None;
            self.start_mic_test();
        }
    }

    fn sync_audio(&self) {
        self.shared.transmit.store(!self.muted && !self.deafened, Ordering::Relaxed);
        self.shared.deafened.store(self.deafened, Ordering::Relaxed);
        if let Some(c) = &self.call {
            c.set_muted(self.muted || self.deafened);
        }
    }

    fn signed_out(&mut self, reason: Problem) {
        self.end_call();
        self.me = None;
        self.session = None;
        self.stage = if self.conn.is_some() { 1 } else { 0 };
        self.busy = false;
        let bad = reason != Problem::NotSignedIn;
        self.set_note(words::problem(self.lang, reason), bad);
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Lang(i) => {
                self.lang = Lang::from_index(i);
                self.settings.lang = self.lang.code().to_string();
                self.save_settings();
            }
            Cmd::SetGuard(g) => {
                self.settings.guard = g.clamp(0, 2) as u8;
                self.apply_settings();
                self.save_settings();
            }
            Cmd::SetPtt(on) => {
                self.settings.push_to_talk = on;
                // no key yet: choose one now
                if on && self.settings.ptt_key.is_empty() {
                    self.binding.store(true, Ordering::Relaxed);
                }
                self.apply_settings();
                self.save_settings();
            }
            Cmd::ChooseKey => {
                self.binding.store(true, Ordering::Relaxed);
                self.start_keys();
            }
            Cmd::Bound(c) => {
                self.settings.ptt_key = c.to_code();
                self.apply_settings();
                self.save_settings();
            }
            Cmd::SetMic(v) => {
                self.settings.mic_volume = v;
                self.apply_settings();
                self.save_settings();
            }
            Cmd::SetSpeaker(v) => {
                self.settings.speaker_volume = v;
                self.apply_settings();
                self.save_settings();
            }
            Cmd::Tick => {
                let own = f32::from_bits(self.shared.own_db.load(Ordering::Relaxed));
                self.own_level = own.is_finite().then(|| own.round() as i32);
            }
            Cmd::Found(found) => {
                if self.stage != 0 {
                    return;
                }
                self.found = found;
                // one box in the café: go straight in
                if self.found.len() == 1 && !self.tried_auto && self.conn.is_none() {
                    self.tried_auto = true;
                    let a = self.found[0].addr.clone();
                    self.connect(a);
                }
            }
            Cmd::PickBox(i) => {
                if let Some(f) = self.found.get(i) {
                    let a = f.addr.clone();
                    self.connect(a);
                }
            }
            Cmd::ConnectTo(a) => {
                if !a.trim().is_empty() {
                    self.connect(net::normalize(&a));
                }
            }
            Cmd::Connected(g, r) => {
                if g != self.generation {
                    return;
                }
                match r {
                    Ok(conn) => {
                        self.conn = Some(conn);
                        self.reconnecting = false;
                    }
                    Err(e) => {
                        log::info!("box: {e}");
                        if self.reconnecting {
                            let tx = self.tx.clone();
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(2)).await;
                                let _ = tx.send(Cmd::Retry(g));
                            });
                        } else {
                            let a = self.addr.clone().unwrap_or_default();
                            self.set_note(words::cannot_reach(self.lang, &a), true);
                            self.stage = 0;
                        }
                    }
                }
            }
            Cmd::Retry(g) => {
                if g == self.generation && self.reconnecting {
                    if let Some(a) = self.addr.clone() {
                        self.connect(a);
                    }
                }
            }
            Cmd::Net(g, e) => {
                if g != self.generation {
                    return;
                }
                match e {
                    net::Event::Up => {}
                    net::Event::Down => {
                        self.conn = None;
                        if self.me.is_some() {
                            // keep the screen and the call; come back by ourselves
                            self.reconnecting = true;
                            let tx = self.tx.clone();
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(1)).await;
                                let _ = tx.send(Cmd::Retry(g));
                            });
                        } else {
                            self.stage = 0;
                            self.tried_auto = false;
                            let a = self.addr.clone().unwrap_or_default();
                            self.set_note(words::cannot_reach(self.lang, &a), true);
                        }
                    }
                    net::Event::From(m) => self.from_box(m),
                }
            }
            Cmd::Sign(name, pin, mode) => {
                let pin = western_digits(pin.trim());
                self.busy = true;
                self.set_note(String::new(), false);
                self.send(if mode == 1 { ToBox::Register { name, pin } } else { ToBox::SignIn { name, pin } });
            }
            Cmd::Select(room) | Cmd::OpenVoice(room) => {
                self.view_voice = matches!(cmd, Cmd::OpenVoice(_));
                if self.selected != Some(room) {
                    self.search.clear();
                }
                self.selected = Some(room);
                self.unread.remove(&room);
                if !self.messages.contains_key(&room) {
                    self.send(ToBox::History { room });
                }
            }
            Cmd::Search(text) => self.search = text,
            Cmd::SetInput(i) => {
                self.input = if i <= 0 { String::new() } else { self.inputs.get(i as usize - 1).cloned().unwrap_or_default() };
                self.devices_changed();
            }
            Cmd::SetOutput(i) => {
                self.output = if i <= 0 { String::new() } else { self.outputs.get(i as usize - 1).cloned().unwrap_or_default() };
                self.devices_changed();
            }
            Cmd::MicTest => {
                if self.mic_testing {
                    self.stop_mic_test();
                } else {
                    self.start_mic_test();
                }
            }
            Cmd::TestSound => {
                // the speakers must be open to play it
                if self.call.is_none() && self.mic_test.is_none() {
                    let (ftx, frx) = mpsc::channel(8);
                    let engine = audio::start(self.shared.clone(), self.input.clone(), self.output.clone(), ftx);
                    self.mic_test = Some((engine, frx));
                }
                self.shared.play_test_sound();
            }
            Cmd::SettingsOpen(open) => {
                if open {
                    self.inputs = audio::input_names();
                    self.outputs = audio::output_names();
                } else if self.mic_testing || self.mic_test.is_some() {
                    self.stop_mic_test();
                }
            }
            Cmd::NewRoom(name, limit, locked) => {
                if self.mic_test.is_some() {
                    self.stop_mic_test();
                }
                self.send(ToBox::CreateRoom { name, limit: limit.clamp(0, proto::ROOM_LIMIT_MAX as i32) as u8, locked });
            }
            Cmd::LockRoom(on) => {
                if let Some(room) = self.my_room() {
                    self.send(ToBox::EditRoom { room, name: None, limit: None, locked: Some(on) });
                }
            }
            Cmd::RoomLimit(n) => {
                if let Some(room) = self.my_room() {
                    self.send(ToBox::EditRoom { room, name: None, limit: Some(n.clamp(0, proto::ROOM_LIMIT_MAX as i32) as u8), locked: None });
                }
            }
            Cmd::CloseRoom => {
                if let Some(room) = self.my_room() {
                    self.send(ToBox::CloseRoom { room });
                }
            }
            Cmd::Join(room) => {
                // joining shows the call
                self.selected = Some(room);
                self.view_voice = true;
                self.unread.remove(&room);
                if self.voice_room == Some(room) && self.call.is_some() {
                    return;
                }
                // the microphone check's own devices close before the call opens them
                if self.mic_test.is_some() {
                    self.stop_mic_test();
                }
                self.end_call();
                self.voice_room = Some(room);
                self.send(ToBox::JoinVoice { room });
            }
            Cmd::Leave => {
                self.end_call();
                self.send(ToBox::LeaveVoice);
            }
            Cmd::Mute => {
                if self.deafened {
                    self.deafened = false;
                    self.muted = false;
                } else {
                    self.muted = !self.muted;
                }
                self.sync_audio();
                self.send(ToBox::VoiceState { muted: self.muted || self.deafened, deafened: self.deafened });
            }
            Cmd::Deafen => {
                self.deafened = !self.deafened;
                self.sync_audio();
                self.send(ToBox::VoiceState { muted: self.muted || self.deafened, deafened: self.deafened });
            }
            Cmd::Send(text) => {
                if let Some(room) = self.selected {
                    self.send(ToBox::Say { room, text });
                }
            }
            Cmd::SignOut => {
                self.send(ToBox::SignOut);
            }
            Cmd::Dismiss => self.announcement.clear(),
            Cmd::OtherCafe => {
                self.generation += 1;
                self.conn = None;
                self.addr = None;
                self.stage = 0;
                self.found.clear();
                self.tried_auto = true;
                self.set_note(String::new(), false);
            }
            Cmd::CallReady(g, r) => {
                if g != self.call_generation {
                    return;
                }
                match r {
                    Ok(call) => {
                        self.call = Some(call);
                        self.sync_audio();
                        // remove the "Join" state only once the voice really works
                    }
                    Err(e) => {
                        log::error!("voice: {e:#}");
                        self.voice_room = None;
                        self.send(ToBox::LeaveVoice);
                        self.announcement = words::voice_failed(self.lang);
                    }
                }
            }
            Cmd::Call(e) => match e {
                voice::CallEvent::Speakers(ids) => self.speakers = ids.into_iter().collect(),
                voice::CallEvent::Ended(why) => {
                    log::info!("call ended: {why}");
                    if self.call.is_some() {
                        self.end_call();
                        self.send(ToBox::LeaveVoice);
                    }
                }
                _ => {}
            },
        }
    }

    fn from_box(&mut self, m: ToPlayer) {
        match m {
            ToPlayer::Cafe { name, .. } => {
                self.cafe = name;
                if let Some(s) = self.session.clone() {
                    self.send(ToBox::Resume { session: s });
                } else {
                    self.stage = 1;
                    self.set_note(String::new(), false);
                }
            }
            ToPlayer::Welcome { me, session, settings } => {
                self.me = Some(me);
                self.session = Some(session);
                match settings {
                    Some(s) => {
                        self.settings = s;
                        self.apply_settings();
                    }
                    None => {
                        // a new account: keep the language chosen at sign-up
                        self.settings.lang = self.lang.code().to_string();
                        self.save_settings();
                    }
                }
                self.volumes_dirty = true;
                self.stage = 2;
                self.busy = false;
                self.set_note(String::new(), false);
                // back after a lost connection: still in a room's voice
                if let (Some(room), true) = (self.voice_room, self.call.is_some()) {
                    self.send(ToBox::JoinVoice { room });
                }
                if let Some(r) = self.selected {
                    self.send(ToBox::History { room: r });
                }
            }
            ToPlayer::Problem { problem } => {
                self.busy = false;
                match problem {
                    Problem::SessionOver => {
                        self.session = None;
                        self.end_call();
                        self.me = None;
                        self.stage = 1;
                    }
                    Problem::VoiceDown => {
                        self.end_call();
                        self.announcement = words::problem(self.lang, problem);
                    }
                    Problem::Muted | Problem::MessageLong | Problem::NoSuchRoom | Problem::TooManyRooms | Problem::RoomsOff | Problem::NotYourRoom
                        if self.stage == 2 =>
                    {
                        self.announcement = words::problem(self.lang, problem);
                    }
                    Problem::RoomFull | Problem::RoomLocked if self.stage == 2 => {
                        // the join was refused: not in that room's voice
                        if self.call.is_none() {
                            self.voice_room = None;
                        }
                        self.announcement = words::problem(self.lang, problem);
                    }
                    _ => {}
                }
                if self.stage < 2 {
                    self.set_note(words::problem(self.lang, problem), true);
                }
            }
            ToPlayer::Rooms { rooms } => {
                self.rooms = rooms;
                if self.selected.map(|s| !self.rooms.iter().any(|r| r.id == s)).unwrap_or(true) {
                    self.selected = self.rooms.first().map(|r| r.id);
                    if let Some(r) = self.selected {
                        self.send(ToBox::History { room: r });
                    }
                }
            }
            ToPlayer::People { people } => self.people = people,
            ToPlayer::Message { message } => {
                let mine = self.me.as_ref().is_some_and(|u| u.id == message.author.id);
                if !mine && (self.selected != Some(message.room) || self.view_voice) {
                    self.unread.insert(message.room);
                }
                let list = self.messages.entry(message.room).or_default();
                list.push(message);
                if list.len() > KEEP {
                    list.drain(..list.len() - KEEP);
                }
            }
            ToPlayer::History { room, messages } => {
                self.messages.insert(room, messages);
            }
            ToPlayer::Deleted { room, message } => {
                if let Some(list) = self.messages.get_mut(&room) {
                    list.retain(|m| m.id != message);
                }
            }
            ToPlayer::Cleared { room } => {
                self.messages.insert(room, vec![]);
                self.unread.remove(&room);
            }
            ToPlayer::RoomMade { room } => {
                // the box puts me in it right away: open its call
                self.end_call();
                self.voice_room = Some(room);
                self.selected = Some(room);
                self.view_voice = true;
                self.messages.entry(room).or_default();
            }
            ToPlayer::Voice { room, port, token, bitrate } => {
                if bitrate > 0 {
                    self.bitrate = bitrate;
                }
                if self.voice_room != Some(room) || self.call.is_some() {
                    // a fresh token for the room we are already in (after reconnecting)
                    return;
                }
                let host = net::host_of(self.addr.as_deref().unwrap_or("127.0.0.1"));
                let url = format!("ws://{host}:{port}");
                self.call_generation += 1;
                let g = self.call_generation;
                let (tx, shared, devices) = (self.tx.clone(), self.shared.clone(), self.devices());
                let rate = if self.bitrate > 0 { self.bitrate as u64 } else { 96_000 };
                tokio::spawn(async move {
                    let (etx, mut erx) = mpsc::unbounded_channel();
                    let r = voice::Call::connect(
                        format!("room-{room}"),
                        &url,
                        &token,
                        shared,
                        devices,
                        HashMap::new(),
                        // the café's network has room: the rate the café chose
                        voice::Quality { bitrate: rate, music: false },
                        etx,
                    )
                    .await;
                    let _ = tx.send(Cmd::CallReady(g, r));
                    while let Some(e) = erx.recv().await {
                        if tx.send(Cmd::Call(e)).is_err() {
                            break;
                        }
                    }
                });
            }
            ToPlayer::VoiceLeft => self.end_call(),
            ToPlayer::Announcement { text } => self.announcement = text,
            ToPlayer::SignedOut { reason } => self.signed_out(reason),
            ToPlayer::Pong => {}
        }
    }

    /// Put the state on screen
    fn render(&mut self) {
        LOOKING.store(self.stage == 0 && self.conn.is_none(), Ordering::Relaxed);
        let lang = self.lang;
        let me_id = self.me.as_ref().map(|u| u.id);
        let speaking = |id: i64| self.speakers.contains(&format!("u{id}"));
        let room_name = |id: i64| self.rooms.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
        // a room's people: the café's, then those who join from Zrzur
        let members_of = |r: &Room| -> Vec<VoiceMember> {
            let mut v: Vec<VoiceMember> = r
                .voice
                .iter()
                .map(|v| VoiceMember {
                    name: v.user.name.clone().into(),
                    tint: tint(v.user.id),
                    muted: v.muted,
                    deafened: v.deafened,
                    speaking: speaking(v.user.id),
                    me: Some(v.user.id) == me_id,
                    outside: false,
                })
                .collect();
            let outside = |name: &str, speaking: bool| VoiceMember {
                name: name.into(),
                tint: Color::from_rgb_u8(0x8B, 0x93, 0xB5),
                muted: false,
                deafened: false,
                speaking,
                me: false,
                outside: true,
            };
            if r.outside_people.is_empty() {
                // an older box carries everyone from Zrzur as one voice, "zrzur"
                let one = self.speakers.contains(zrzur_cafe_proto::BRIDGE_ID);
                v.extend(r.outside.iter().map(|n| outside(n, one)));
            } else {
                // each one is their own voice in the room
                v.extend(r.outside_people.iter().map(|p| outside(&p.name, self.speakers.contains(&p.id))));
            }
            v
        };
        let rooms: Vec<RoomData> = self
            .rooms
            .iter()
            .map(|r| RoomData {
                id: r.id as i32,
                name: r.name.clone().into(),
                selected: Some(r.id) == self.selected,
                mine: Some(r.id) == self.voice_room,
                unread: self.unread.contains(&r.id),
                made: r.made_by.is_some(),
                owned: r.made_by.as_ref().is_some_and(|u| Some(u.id) == me_id),
                maker: r.made_by.as_ref().map(|u| u.name.clone()).unwrap_or_default().into(),
                locked: r.locked,
                limit: r.limit as i32,
                linked: r.linked,
                members: members_of(r),
            })
            .collect();
        // where each person's voice is
        let voice_of = |id: i64| {
            self.rooms.iter().enumerate().find_map(|(i, r)| r.voice.iter().find(|v| v.user.id == id).map(|v| (i, r.name.clone(), v.muted, v.deafened)))
        };
        let mut people: Vec<(Option<usize>, PersonRow)> = self
            .people
            .iter()
            .map(|p| {
                let v = voice_of(p.user.id);
                (
                    v.as_ref().map(|v| v.0),
                    PersonRow {
                        name: p.user.name.clone().into(),
                        tint: tint(p.user.id),
                        pc: p.pc.clone().into(),
                        room: v.as_ref().map(|v| v.1.clone()).unwrap_or_default().into(),
                        me: Some(p.user.id) == me_id,
                        speaking: speaking(p.user.id),
                        muted: v.as_ref().is_some_and(|v| v.2),
                        deafened: v.as_ref().is_some_and(|v| v.3),
                    },
                )
            })
            .collect();
        // you first, then by PC (PC-2 before PC-10)
        people.sort_by(|(_, a), (_, b)| b.me.cmp(&a.me).then_with(|| natural(&a.pc).cmp(&natural(&b.pc))));
        // grouped as Zrzur groups members: each room's voice, then the rest
        let strings = words::strings(lang);
        let mut groups: Vec<(String, Vec<PersonRow>)> = vec![];
        for (i, r) in self.rooms.iter().enumerate() {
            let in_it: Vec<PersonRow> = people.iter().filter(|(g, _)| *g == Some(i)).map(|(_, p)| p.clone()).collect();
            if !in_it.is_empty() {
                groups.push((r.name.clone(), in_it));
            }
        }
        let rest: Vec<PersonRow> = people.iter().filter(|(g, _)| g.is_none()).map(|(_, p)| p.clone()).collect();
        if !rest.is_empty() {
            groups.push((strings.in_cafe.to_string(), rest));
        }
        let people: Vec<PersonRow> = people.into_iter().map(|(_, p)| p).collect();
        // the open room's call
        let sel = self.selected.and_then(|s| self.rooms.iter().find(|r| r.id == s));
        let tiles: Vec<VoiceMember> = sel.map(members_of).unwrap_or_default();
        // the open room as its header shows it; may I go in?
        let here = self.voice_room.is_some() && self.voice_room == self.selected;
        let room_info = sel
            .map(|r| {
                let owned = r.made_by.as_ref().is_some_and(|u| Some(u.id) == me_id);
                let blocked = if here || owned {
                    0
                } else if r.locked {
                    1
                } else if r.limit > 0 && r.voice.len() >= r.limit as usize {
                    2
                } else {
                    0
                };
                RoomInfo {
                    made: r.made_by.is_some(),
                    owned,
                    maker: r.made_by.as_ref().map(|u| u.name.clone()).unwrap_or_default().into(),
                    locked: r.locked,
                    limit: r.limit as i32,
                    linked: r.linked,
                    blocked,
                    count: (r.voice.len() + r.outside.len().max(r.outside_people.len())) as i32,
                }
            })
            .unwrap_or_default();
        let needle = self.search.trim().to_lowercase();
        let mut msgs: Vec<Msg> = vec![];
        let mut last: Option<(i64, i64)> = None;
        let mut last_day: Option<i64> = None;
        let today = local_day(now());
        if let Some(list) = self.selected.and_then(|r| self.messages.get(&r)) {
            for m in list.iter().filter(|m| needle.is_empty() || m.text.to_lowercase().contains(&needle) || m.author.name.to_lowercase().contains(&needle)) {
                let d = local_day(m.at);
                let day = if last_day != Some(d) { words::day(lang, today - d, &date(m.at)) } else { String::new() };
                last_day = Some(d);
                // one head per author for messages close together
                let head = !day.is_empty() || !matches!(last, Some((a, at)) if a == m.author.id && m.at - at < 300);
                last = Some((m.author.id, m.at));
                let remote = m.author.id < 0;
                let author = if remote { m.author.name.trim_end_matches(" · Zrzur").to_string() } else { m.author.name.clone() };
                msgs.push(Msg {
                    author: author.clone().into(),
                    tint: if remote { Color::from_rgb_u8(0xA1, 0xA5, 0xB8) } else { tint(m.author.id) },
                    text: m.text.clone().into(),
                    time: clock(m.at).into(),
                    head,
                    rtl: words::reads_rtl(&m.text),
                    remote,
                    me: Some(m.author.id) == me_id,
                    day: day.into(),
                });
            }
        }
        let found: Vec<FoundBox> = self.found.iter().map(|f| FoundBox { cafe: f.info.cafe.clone().into(), addr: f.addr.clone().into() }).collect();
        let chat_title = self.selected.map(room_name).unwrap_or_default();
        let voice_room = self.voice_room.map(room_name).unwrap_or_default();
        let (me_name, me_tint) = self.me.as_ref().map(|u| (u.name.clone(), tint(u.id))).unwrap_or_default();
        let default = words::system_default(lang);
        let list = |names: &[String], chosen: &str| -> (Vec<SharedString>, i32) {
            let mut items = vec![SharedString::from(default.as_str())];
            items.extend(names.iter().map(|n| SharedString::from(n.as_str())));
            // a chosen device that is gone still shows, so it can be changed
            let mut index = names.iter().position(|n| n == chosen).map(|i| i as i32 + 1).unwrap_or(0);
            if !chosen.is_empty() && index == 0 {
                items.push(chosen.into());
                index = items.len() as i32 - 1;
            }
            (items, index)
        };
        let (inputs, input_index) = list(&self.inputs, &self.input);
        let (outputs, output_index) = list(&self.outputs, &self.output);
        let v = View {
            strings,
            groups,
            tiles,
            view_voice: self.view_voice,
            selected_room: self.selected.unwrap_or(-1) as i32,
            call_room: self.voice_room.unwrap_or(-1) as i32,
            here,
            room_info,
            inputs,
            outputs,
            input_index,
            output_index,
            mic_testing: self.mic_testing,
            lang: lang.index(),
            rtl: lang.rtl(),
            stage: self.stage,
            found,
            note: self.note.clone(),
            note_bad: self.note_bad,
            cafe: self.cafe.clone(),
            busy: self.busy,
            rooms,
            msgs,
            people,
            chat_title,
            me_name,
            me_tint,
            me_pc: self.pc.clone(),
            me_speaking: me_id.is_some_and(speaking),
            in_voice: self.call.is_some(),
            voice_room,
            muted: self.muted || self.deafened,
            deafened: self.deafened,
            announcement: self.announcement.clone(),
            reconnecting: self.reconnecting,
            lang_names: words::ALL.iter().map(|l| SharedString::from(l.name())).collect(),
            guard: self.settings.guard as i32,
            ptt: self.settings.push_to_talk,
            ptt_key: Combo::from_code(&self.settings.ptt_key).map(|c| c.label()).unwrap_or_else(|| "—".into()),
            choosing_key: self.binding.load(Ordering::Relaxed),
            volumes: self.volumes_dirty.then_some((self.settings.mic_volume, self.settings.speaker_volume)),
            own_level: self.own_level.map(|d| format!("{d} dB")).unwrap_or_default(),
        };
        self.volumes_dirty = false;
        let _ = self.ui.upgrade_in_event_loop(move |ui| v.apply(&ui));
    }
}

/// Moving or resizing the window runs the system's own loop, which eats the
/// mouse button's release: without this the strip or edge we pressed keeps
/// the pointer, and the next click (on close, say) goes to it again.
fn release_pointer(ui: &AppWindow) {
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        if let Some(ui) = w.upgrade() {
            use slint::platform::{PointerEventButton, WindowEvent};
            let position = slint::LogicalPosition::new(-1.0, -1.0);
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
            ui.window().dispatch_event(WindowEvent::PointerExited);
        }
    });
}

/// Where the mouse is now, in the window's own pixels (Windows)
#[cfg(target_os = "windows")]
fn cursor_in(w: &slint::winit_030::winit::window::Window) -> Option<(f32, f32)> {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(p: *mut Point) -> i32;
        fn ScreenToClient(hwnd: isize, p: *mut Point) -> i32;
    }
    let RawWindowHandle::Win32(h) = w.window_handle().ok()?.as_raw() else { return None };
    let mut p = Point { x: 0, y: 0 };
    // SAFETY: plain Win32 calls on our own window with a valid out pointer
    let ok = unsafe { GetCursorPos(&mut p) != 0 && ScreenToClient(h.hwnd.get(), &mut p) != 0 };
    ok.then_some((p.x as f32, p.y as f32))
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The local calendar day of a moment, as a number (for "Today", "Yesterday")
fn local_day(at: i64) -> i64 {
    use chrono::{Datelike, TimeZone};
    chrono::Local.timestamp_opt(at, 0).single().map(|t| t.num_days_from_ce() as i64).unwrap_or(0)
}

fn date(at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(at, 0).single().map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// "PC-2" before "PC-10"
fn natural(s: &str) -> (String, u64) {
    let digits: String = s.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    (s[..s.len() - digits.len()].to_lowercase(), digits.parse().unwrap_or(0))
}

/// A room as the window shows it (its list of people becomes a model on the UI's thread)
struct RoomData {
    id: i32,
    name: SharedString,
    selected: bool,
    mine: bool,
    unread: bool,
    made: bool,
    owned: bool,
    maker: SharedString,
    locked: bool,
    limit: i32,
    linked: bool,
    members: Vec<VoiceMember>,
}

/// What the window shows (built on the app's thread, applied on the UI's)
struct View {
    strings: Strings,
    groups: Vec<(String, Vec<PersonRow>)>,
    tiles: Vec<VoiceMember>,
    view_voice: bool,
    selected_room: i32,
    call_room: i32,
    here: bool,
    room_info: RoomInfo,
    inputs: Vec<SharedString>,
    outputs: Vec<SharedString>,
    input_index: i32,
    output_index: i32,
    mic_testing: bool,
    lang: i32,
    rtl: bool,
    stage: i32,
    found: Vec<FoundBox>,
    note: String,
    note_bad: bool,
    cafe: String,
    busy: bool,
    rooms: Vec<RoomData>,
    msgs: Vec<Msg>,
    people: Vec<PersonRow>,
    chat_title: String,
    me_name: String,
    me_tint: Color,
    me_pc: String,
    me_speaking: bool,
    in_voice: bool,
    voice_room: String,
    muted: bool,
    deafened: bool,
    announcement: String,
    reconnecting: bool,
    lang_names: Vec<SharedString>,
    guard: i32,
    ptt: bool,
    ptt_key: String,
    choosing_key: bool,
    volumes: Option<(f32, f32)>,
    own_level: String,
}

impl View {
    fn apply(self, ui: &AppWindow) {
        let g = ui.global::<Cafe>();
        g.set_s(self.strings);
        g.set_lang(self.lang);
        g.set_rtl(self.rtl);
        g.set_stage(self.stage);
        g.set_found(ModelRc::new(VecModel::from(self.found)));
        g.set_note(self.note.into());
        g.set_note_bad(self.note_bad);
        g.set_cafe(self.cafe.into());
        g.set_busy(self.busy);
        let rooms: Vec<RoomRow> = self
            .rooms
            .into_iter()
            .map(|r| RoomRow {
                id: r.id,
                name: r.name,
                selected: r.selected,
                mine: r.mine,
                unread: r.unread,
                made: r.made,
                owned: r.owned,
                maker: r.maker,
                locked: r.locked,
                limit: r.limit,
                linked: r.linked,
                members: ModelRc::new(VecModel::from(r.members)),
            })
            .collect();
        g.set_rooms(ModelRc::new(VecModel::from(rooms)));
        g.set_messages(ModelRc::new(VecModel::from(self.msgs)));
        g.set_people(ModelRc::new(VecModel::from(self.people)));
        g.set_chat_title(self.chat_title.into());
        g.set_me_name(self.me_name.into());
        g.set_me_tint(self.me_tint);
        g.set_me_pc(self.me_pc.into());
        g.set_me_speaking(self.me_speaking);
        g.set_in_voice(self.in_voice);
        g.set_voice_room(self.voice_room.into());
        g.set_muted(self.muted);
        g.set_deafened(self.deafened);
        g.set_announcement(self.announcement.into());
        g.set_reconnecting(self.reconnecting);
        g.set_lang_names(ModelRc::new(VecModel::from(self.lang_names)));
        g.set_guard_level(self.guard);
        g.set_ptt(self.ptt);
        g.set_ptt_key_label(self.ptt_key.into());
        g.set_choosing_key(self.choosing_key);
        if let Some((mic, speaker)) = self.volumes {
            g.set_mic_volume(mic);
            g.set_speaker_volume(speaker);
        }
        g.set_own_level(self.own_level.into());
        let groups: Vec<PeopleGroup> =
            self.groups.into_iter().map(|(title, people)| PeopleGroup { title: title.into(), people: ModelRc::new(VecModel::from(people)) }).collect();
        g.set_people_groups(ModelRc::new(VecModel::from(groups)));
        g.set_tiles(ModelRc::new(VecModel::from(self.tiles)));
        g.set_view_voice(self.view_voice);
        g.set_selected_room(self.selected_room);
        g.set_call_room(self.call_room);
        g.set_here(self.here);
        g.set_room_info(self.room_info);
        g.set_inputs(ModelRc::new(VecModel::from(self.inputs)));
        g.set_outputs(ModelRc::new(VecModel::from(self.outputs)));
        g.set_input_index(self.input_index);
        g.set_output_index(self.output_index);
        g.set_mic_testing(self.mic_testing);
    }
}

/// Our own window: no light system frame. Windows: frameless with the
/// system's shadow and round corners (our strip has the buttons). macOS: the
/// title bar is see-through and its three buttons sit on our strip.
fn select_backend() -> Result<(), slint::PlatformError> {
    let selector = slint::BackendSelector::new().backend_name("winit".into());
    // macOS: the software renderer. The OpenGL one showed stale or garbled
    // frames when a dialog opened (seen on the Apple silicon test Macs);
    // SLINT_BACKEND still picks another.
    #[cfg(target_os = "macos")]
    let selector = if std::env::var_os("SLINT_BACKEND").is_none() { selector.renderer_name("software".into()) } else { selector };
    selector
        .with_winit_window_attributes_hook(|attrs| {
            use slint::winit_030::winit::window::Theme;
            let attrs = attrs.with_theme(Some(Theme::Dark));
            #[cfg(target_os = "macos")]
            let attrs = {
                use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
                attrs.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
            };
            #[cfg(target_os = "windows")]
            let attrs = {
                use slint::winit_030::winit::platform::windows::{CornerPreference, IconExtWindows, WindowAttributesExtWindows};
                use slint::winit_030::winit::window::Icon;
                let attrs = attrs.with_decorations(false).with_undecorated_shadow(true).with_corner_preference(CornerPreference::Round);
                // the taskbar's big icon: the one build.rs puts in the program
                match Icon::from_resource(1, None) {
                    Ok(icon) => attrs.with_taskbar_icon(Some(icon)),
                    Err(_) => attrs,
                }
            };
            attrs
        })
        .select()
}

/// Screenshots and demos against a running box, with a test account:
/// `ZRZUR_CAFE_DEMO=<name>:<pin>:<screen>` signs in (or makes the account)
/// and opens one screen: `rooms`, `chat:<room>`, `call:<room>` (joins its
/// voice, muted), `settings:<0|1|2>` or `new-room`.
fn demo(ui: &AppWindow, tx: &mpsc::UnboundedSender<Cmd>, rt: &tokio::runtime::Runtime) {
    let Ok(spec) = std::env::var("ZRZUR_CAFE_DEMO") else { return };
    let mut parts = spec.splitn(3, ':');
    let (Some(name), Some(pin)) = (parts.next().map(str::to_string), parts.next().map(str::to_string)) else { return };
    let screen = parts.next().unwrap_or("rooms").to_string();
    let (tx, w) = (tx.clone(), ui.as_weak());
    rt.spawn(async move {
        let wait = |ms| tokio::time::sleep(Duration::from_millis(ms));
        wait(2000).await;
        log::info!("demo: signing in as {name}, then {screen}");
        let _ = tx.send(Cmd::Sign(name.clone(), pin.clone(), 0));
        wait(1500).await;
        // no such account yet: make it
        let _ = w.upgrade_in_event_loop(move |ui| {
            let g = ui.global::<Cafe>();
            log::info!("demo: stage {}", g.get_stage());
            if g.get_stage() == 1 {
                g.invoke_sign(name.into(), pin.into(), 1);
            }
        });
        wait(1500).await;
        let (what, arg) = screen.split_once(':').unwrap_or((screen.as_str(), ""));
        let n: i64 = arg.parse().unwrap_or(0);
        match what {
            "chat" => drop(tx.send(Cmd::Select(n))),
            "call" => {
                let _ = tx.send(Cmd::Select(n));
                let _ = tx.send(Cmd::Join(n));
                wait(1500).await;
                let _ = tx.send(Cmd::Mute);
                let _ = tx.send(Cmd::OpenVoice(n));
            }
            "settings" | "new-room" => {
                let settings = what == "settings";
                let _ = w.upgrade_in_event_loop(move |ui| {
                    let g = ui.global::<Cafe>();
                    if settings {
                        g.set_settings_page(n as i32);
                        g.set_settings_open(true);
                    } else {
                        g.set_new_room_open(true);
                    }
                });
            }
            _ => {}
        }
    });
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,livekit=warn,libwebrtc=warn")).init();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let a = args();
    if !a.multi && already_open() {
        return Ok(());
    }
    select_backend()?;
    let ui = AppWindow::new()?;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let (tx, mut rx) = mpsc::unbounded_channel::<Cmd>();

    // the window's buttons
    {
        let g = ui.global::<Cafe>();
        let t = tx.clone();
        g.on_set_lang(move |i| drop(t.send(Cmd::Lang(i))));
        let t = tx.clone();
        g.on_pick_box(move |i| drop(t.send(Cmd::PickBox(i as usize))));
        let t = tx.clone();
        g.on_connect_to(move |s| drop(t.send(Cmd::ConnectTo(s.to_string()))));
        let t = tx.clone();
        g.on_sign(move |n, p, m| drop(t.send(Cmd::Sign(n.to_string(), p.to_string(), m))));
        let t = tx.clone();
        g.on_select_room(move |r| drop(t.send(Cmd::Select(r as i64))));
        let t = tx.clone();
        g.on_join_voice(move |r| drop(t.send(Cmd::Join(r as i64))));
        let t = tx.clone();
        g.on_leave_voice(move || drop(t.send(Cmd::Leave)));
        let t = tx.clone();
        g.on_toggle_mute(move || drop(t.send(Cmd::Mute)));
        let t = tx.clone();
        g.on_toggle_deafen(move || drop(t.send(Cmd::Deafen)));
        let t = tx.clone();
        g.on_send(move |s| drop(t.send(Cmd::Send(s.to_string()))));
        let t = tx.clone();
        g.on_sign_out(move || drop(t.send(Cmd::SignOut)));
        let t = tx.clone();
        g.on_dismiss_announcement(move || drop(t.send(Cmd::Dismiss)));
        let t = tx.clone();
        g.on_other_cafe(move || drop(t.send(Cmd::OtherCafe)));
        let t = tx.clone();
        g.on_set_guard(move |g| drop(t.send(Cmd::SetGuard(g))));
        let t = tx.clone();
        g.on_set_ptt(move |on| drop(t.send(Cmd::SetPtt(on))));
        let t = tx.clone();
        g.on_choose_key(move || drop(t.send(Cmd::ChooseKey)));
        let t = tx.clone();
        g.on_set_mic(move |v| drop(t.send(Cmd::SetMic(v))));
        let t = tx.clone();
        g.on_set_speaker(move |v| drop(t.send(Cmd::SetSpeaker(v))));
        let t = tx.clone();
        g.on_open_voice(move |r| drop(t.send(Cmd::OpenVoice(r as i64))));
        let t = tx.clone();
        g.on_create_room(move |name, limit, locked| drop(t.send(Cmd::NewRoom(name.to_string(), limit, locked))));
        let t = tx.clone();
        g.on_lock_room(move |on| drop(t.send(Cmd::LockRoom(on))));
        let t = tx.clone();
        g.on_room_limit(move |n| drop(t.send(Cmd::RoomLimit(n))));
        let t = tx.clone();
        g.on_close_room(move || drop(t.send(Cmd::CloseRoom)));
        let t = tx.clone();
        g.on_search(move |s| drop(t.send(Cmd::Search(s.to_string()))));
        let t = tx.clone();
        g.on_set_input(move |i| drop(t.send(Cmd::SetInput(i))));
        let t = tx.clone();
        g.on_set_output(move |i| drop(t.send(Cmd::SetOutput(i))));
        let t = tx.clone();
        g.on_mic_test(move || drop(t.send(Cmd::MicTest)));
        let t = tx.clone();
        g.on_test_sound(move || drop(t.send(Cmd::TestSound)));
        let t = tx.clone();
        g.on_settings_toggled(move |open| drop(t.send(Cmd::SettingsOpen(open))));
    }

    // our own top strip: move, minimize, maximize, close, and the edges
    {
        let g = ui.global::<Cafe>();
        g.set_mac(cfg!(target_os = "macos"));
        g.set_cjk_font(if cfg!(target_os = "macos") { "PingFang SC" } else { "Microsoft YaHei UI" }.into());
        g.set_frameless(cfg!(target_os = "windows"));
        let w = ui.as_weak();
        g.on_drag_window(move || {
            use slint::winit_030::WinitWindowAccessor;
            if let Some(ui) = w.upgrade() {
                ui.window().with_winit_window(|w| {
                    let _ = w.drag_window();
                });
                release_pointer(&ui);
            }
        });
        let w = ui.as_weak();
        g.on_minimize_window(move || {
            if let Some(ui) = w.upgrade() {
                ui.window().set_minimized(true);
            }
        });
        let w = ui.as_weak();
        g.on_maximize_window(move || {
            if let Some(ui) = w.upgrade() {
                let full = !ui.window().is_maximized();
                ui.window().set_maximized(full);
                ui.global::<Cafe>().set_maximized(full);
            }
        });
        let w = ui.as_weak();
        g.on_close_window(move || {
            if let Some(ui) = w.upgrade() {
                let _ = ui.hide();
            }
            let _ = slint::quit_event_loop();
        });
        let w = ui.as_weak();
        g.on_resize_window(move |direction| {
            use slint::winit_030::winit::window::ResizeDirection as D;
            use slint::winit_030::WinitWindowAccessor;
            let direction = match direction {
                0 => D::East,
                1 => D::North,
                2 => D::NorthEast,
                3 => D::NorthWest,
                4 => D::South,
                5 => D::SouthEast,
                6 => D::SouthWest,
                _ => D::West,
            };
            if let Some(ui) = w.upgrade() {
                ui.window().with_winit_window(|w| {
                    let _ = w.drag_resize_window(direction);
                });
                release_pointer(&ui);
            }
        });
    }

    // Windows does not run our own key hook while our window is in front:
    // its keys reach the listener this way (choosing the key, push to talk)
    #[cfg(target_os = "windows")]
    {
        use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
        use slint::winit_030::winit::platform::scancode::PhysicalKeyExtScancode;
        use slint::winit_030::{EventResult, WinitWindowAccessor};
        ui.window().on_winit_window_event(move |window, event| {
            // a press where the window last saw the mouse is not always where
            // it is: some tools (remote control, overlays) move the cursor
            // without telling the window. Read the real place first.
            match event {
                WindowEvent::KeyboardInput { event, .. } => {
                    if let Some(input) = event.physical_key.to_scancode().and_then(zrzur_hotkey::key_from_scancode) {
                        zrzur_hotkey::feed(input, event.state == ElementState::Pressed);
                    }
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    let b = match button {
                        MouseButton::Middle => Some(2),
                        MouseButton::Back => Some(3),
                        MouseButton::Forward => Some(4),
                        _ => None,
                    };
                    if let Some(b) = b {
                        zrzur_hotkey::feed(Input::Mouse(b), *state == ElementState::Pressed);
                    }
                }
                _ => {}
            }
            // a press or release: at the real place of the mouse (some tools
            // move the cursor without telling the window, and the press
            // would land where it last was)
            if let WindowEvent::MouseInput { state, button, .. } = event {
                use slint::platform::{PointerEventButton as B, WindowEvent as E};
                let b = match button {
                    MouseButton::Left => Some(B::Left),
                    MouseButton::Right => Some(B::Right),
                    MouseButton::Middle => Some(B::Middle),
                    _ => None,
                };
                if let (Some(button), Some(at)) = (b, window.with_winit_window(cursor_in).flatten()) {
                    let scale = window.scale_factor();
                    let position = slint::LogicalPosition::new(at.0 / scale, at.1 / scale);
                    window.dispatch_event(E::PointerMoved { position });
                    window.dispatch_event(if *state == ElementState::Pressed {
                        E::PointerPressed { position, button }
                    } else {
                        E::PointerReleased { position, button }
                    });
                    return EventResult::PreventDefault;
                }
            }
            EventResult::Propagate
        });
    }

    let shared = audio::Shared::new();
    // the Zrzur app's sound: echo control and level, the low cut, RNNoise
    // (Standard), the quiet-room gate; then the café's neighbour guard
    // (apply_settings)
    shared.set_processing(true, true, false);
    shared.rnnoise.store(true, Ordering::Relaxed);

    // the settings' level meter: the microphone's level, 20 times a second,
    // only while the settings are open
    let meter = slint::Timer::default();
    {
        let (w, shared) = (ui.as_weak(), shared.clone());
        meter.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
            if let Some(ui) = w.upgrade() {
                let g = ui.global::<Cafe>();
                if g.get_settings_open() {
                    let rms = shared.level();
                    let db = if rms > 0.0 { 20.0 * rms.log10() } else { -100.0 };
                    g.set_mic_level(((db + 60.0) / 60.0).clamp(0.0, 1.0));
                } else if g.get_mic_level() != 0.0 {
                    g.set_mic_level(0.0);
                }
            }
        });
    }

    let mut app = App {
        ui: ui.as_weak(),
        tx: tx.clone(),
        lang: a.lang,
        pc: a.pc,
        stage: 0,
        found: vec![],
        tried_auto: a.addr.is_some(),
        addr: None,
        conn: None,
        generation: 0,
        cafe: String::new(),
        me: None,
        session: None,
        rooms: vec![],
        people: vec![],
        selected: None,
        messages: HashMap::new(),
        note: String::new(),
        note_bad: false,
        busy: false,
        reconnecting: false,
        announcement: String::new(),
        voice_room: None,
        call: None,
        call_generation: 0,
        muted: false,
        deafened: false,
        speakers: HashSet::new(),
        shared,
        settings: Settings::default(),
        binding: Arc::default(),
        ptt_combo: Arc::default(),
        own_level: None,
        volumes_dirty: true,
        view_voice: false,
        bitrate: 0,
        unread: HashSet::new(),
        search: String::new(),
        input: String::new(),
        output: String::new(),
        inputs: vec![],
        outputs: vec![],
        mic_test: None,
        mic_testing: false,
    };
    app.settings.lang = app.lang.code().to_string();
    app.apply_settings();

    let first = a.addr.clone();
    rt.spawn(async move {
        if let Some(addr) = first {
            app.connect(net::normalize(&addr));
        }
        app.render();
        while let Some(cmd) = rx.recv().await {
            // a tick redraws only when the learned level moved
            let tick = matches!(cmd, Cmd::Tick);
            let before = app.own_level;
            app.handle(cmd);
            if tick && before == app.own_level {
                continue;
            }
            // take whatever else is waiting before drawing once
            while let Ok(more) = rx.try_recv() {
                app.handle(more);
            }
            app.render();
        }
    });

    let ticks = tx.clone();
    rt.spawn(async move {
        let mut t = tokio::time::interval(Duration::from_millis(500));
        loop {
            t.tick().await;
            if ticks.send(Cmd::Tick).is_err() {
                break;
            }
        }
    });

    // look for boxes while none is chosen
    let looking = tx.clone();
    rt.spawn(async move {
        loop {
            if !LOOKING.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
            let found = net::discover(Duration::from_millis(1200)).await;
            if looking.send(Cmd::Found(found)).is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    demo(&ui, &tx, &rt);

    ui.run()?;
    // the window closed: leave the call cleanly
    drop(tx);
    rt.shutdown_timeout(Duration::from_secs(2));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_digits_become_a_pin() {
        assert_eq!(western_digits("١٢٣٤"), "1234");
        assert_eq!(western_digits("۵۶۷۸"), "5678");
        assert_eq!(western_digits("12a"), "12a");
    }

    #[test]
    fn every_language_has_every_word() {
        for l in [Lang::Ar, Lang::En, Lang::De] {
            let s = words::strings(l);
            assert!(!s.finding.is_empty() && !s.zero_net.is_empty() && !s.pin_hint.is_empty());
            assert!(!words::problem(l, Problem::Banned).is_empty());
        }
    }
}

#[cfg(test)]
mod conf_tests {
    use super::*;

    #[test]
    fn the_installer_s_file_sets_the_box_and_the_pc() {
        let mut a = Args { addr: None, pc: "DESKTOP-1".into(), lang: Lang::En, multi: false };
        read_conf("# written by the installer
box = 192.168.1.10
pc=PC-07
lang=ar
unknown=1
broken line
", &mut a);
        assert_eq!(a.addr.as_deref(), Some("192.168.1.10"));
        assert_eq!(a.pc, "PC-07");
        assert!(matches!(a.lang, Lang::Ar));
        // empty values change nothing
        read_conf("box=
lang=xx", &mut a);
        assert_eq!(a.addr.as_deref(), Some("192.168.1.10"));
        assert!(matches!(a.lang, Lang::Ar));
    }
}
