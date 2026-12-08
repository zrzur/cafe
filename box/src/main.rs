//! `zrzur-cafe-box [--data <folder>] [--livekit <path>] [--voice-ip <ip>] [--no-voice] [--no-browser] [--log <file>]`
//! `zrzur-cafe-box set-owner-password [--data <folder>]` (the password on the next line of input)
//!
//! Starts everything a café needs: the players' door (port 47801), the
//! answer to players looking for the box (UDP 47800), the voice server
//! (7880, 7881, UDP 50000-50200) and the owner screen (port 47802: on this
//! PC only, or also on the café's network once the owner gives it a
//! password).
//!
//! Installed, it runs by itself: as a Windows service (`--service`, started
//! by Windows) or a systemd service on Linux (see `packaging/`).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "console")]

use anyhow::{Context, Result};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zrzur_cafe_box::{db::Db, discover, hub::Hub, owner, player_routes, voice};
use zrzur_cafe_proto::{BoxInfo, BOX_PORT, OWNER_PORT, PROTOCOL};

#[derive(Clone)]
struct Args {
    data: PathBuf,
    livekit: Option<PathBuf>,
    voice_ip: Option<String>,
    no_voice: bool,
    no_browser: bool,
    log: Option<PathBuf>,
    service: bool,
    set_password: bool,
}

const HELP: &str = "zrzur-cafe-box [--data <folder>] [--livekit <livekit-server path>] [--voice-ip <ip>] [--no-voice] [--no-browser] [--log <file>]
zrzur-cafe-box set-owner-password [--data <folder>]   (reads the new password from the next line of input)";

fn args() -> Args {
    let mut a = Args { data: default_data(), livekit: None, voice_ip: None, no_voice: false, no_browser: false, log: None, service: false, set_password: false };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--data" => a.data = it.next().map(PathBuf::from).unwrap_or(a.data),
            "--livekit" => a.livekit = it.next().map(PathBuf::from),
            "--voice-ip" => a.voice_ip = it.next().filter(|ip| ip.parse::<std::net::IpAddr>().is_ok()),
            "--no-voice" => a.no_voice = true,
            "--no-browser" => a.no_browser = true,
            "--log" => a.log = it.next().map(PathBuf::from),
            "--service" => {
                a.service = true;
                a.no_browser = true;
            }
            "set-owner-password" => a.set_password = true,
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "--version" | "-V" => {
                println!("zrzur-cafe-box {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => eprintln!("unknown option {other}"),
        }
    }
    a
}

/// Next to the program (a café box is one folder that can be copied whole)
fn default_data() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("data"))).unwrap_or_else(|| PathBuf::from("data"))
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Log to the console, or to a file (a service has no console); a file over
/// 5 MB starts again
fn start_log(file: Option<&PathBuf>) {
    let mut b = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    if let Some(f) = file {
        if std::fs::metadata(f).map(|m| m.len() > 5 << 20).unwrap_or(false) {
            let _ = std::fs::rename(f, f.with_extension("old.log"));
        }
        if let Ok(out) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            b.target(env_logger::Target::Pipe(Box::new(out)));
        }
    }
    b.init();
}

fn main() -> Result<()> {
    let a = args();
    if a.set_password {
        return set_owner_password(&a);
    }
    #[cfg(windows)]
    if a.service {
        return service::start(a);
    }
    start_log(a.log.as_ref());
    tokio::runtime::Runtime::new()?.block_on(run(a, async {
        let _ = tokio::signal::ctrl_c().await;
    }))
}

/// For a box with no screen: `echo 'the password' | zrzur-cafe-box set-owner-password --data …`.
/// Also opens the owner screen to the café's network.
fn set_owner_password(a: &Args) -> Result<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).context("read the password")?;
    let pw = line.trim_end_matches(['\r', '\n']);
    if pw.chars().count() < owner::PASSWORD_MIN {
        anyhow::bail!("the password needs at least {} characters", owner::PASSWORD_MIN);
    }
    std::fs::create_dir_all(&a.data).with_context(|| format!("make {}", a.data.display()))?;
    let db = Db::open(&a.data.join("cafe.db"))?;
    db.set_setting("owner_password", &zrzur_cafe_box::db::password_hash(pw)?)?;
    db.set_setting("owner_lan", "1")?;
    println!("The owner screen now opens on the café's network with this password (restart the box if it runs).");
    Ok(())
}

/// The box, until `stop` ends
async fn run(a: Args, stop: impl Future<Output = ()>) -> Result<()> {
    log::info!("Zrzur Café box {} starting, data in {}", env!("CARGO_PKG_VERSION"), a.data.display());
    std::fs::create_dir_all(&a.data).with_context(|| format!("make {}", a.data.display()))?;
    let db = Db::open(&a.data.join("cafe.db"))?;
    let cafe = db.setting("cafe")?.unwrap_or_else(|| "Zrzur Café".to_string());
    let keys = voice::Keys {
        key: db.setting_or("voice_key", || format!("CAFE{}", &zrzur_cafe_box::db::new_token()[..8]))?,
        secret: db.setting_or("voice_secret", zrzur_cafe_box::db::new_token)?,
    };
    let owner_key = zrzur_cafe_box::db::new_token();

    let voice_server = if a.no_voice {
        voice::Server::none(keys.clone())
    } else {
        match voice::find_binary(a.livekit.clone()) {
            Some(binary) => match voice::Server::start(voice::Start { binary, data: a.data.clone(), ip: a.voice_ip.clone() }, keys.clone()).await {
                Ok(s) => {
                    log::info!("voice server on port {}", voice::VOICE_PORT);
                    s
                }
                Err(e) => {
                    log::error!("voice is off: {e:#}");
                    voice::Server::none(keys.clone())
                }
            },
            None => {
                log::error!("voice is off: livekit-server not found next to the box (or give --livekit)");
                voice::Server::none(keys.clone())
            }
        }
    };

    let hub = Hub::new(db, cafe.clone(), voice_server);
    // TLS for the optional link with Zrzur
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let link = hub.0.lock().await.link.clone();
    tokio::spawn(zrzur_cafe_box::zrzur::run(hub.clone(), link));
    // voice across to Zrzur, for rooms the owner linked
    tokio::spawn(zrzur_cafe_box::bridge::run(hub.clone()));
    // player rooms left empty close by themselves; a voice server that
    // stopped is started again
    let ticker = hub.clone();
    let voice_keys = keys.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(5));
        let mut next_try = Instant::now();
        loop {
            every.tick().await;
            ticker.tick().await;
            let stopped = ticker.0.lock().await.voice.stopped();
            if let Some(how) = stopped {
                if Instant::now() < next_try {
                    continue;
                }
                log::error!("the voice server stopped; starting it again");
                match voice::Server::start(how, voice_keys.clone()).await {
                    Ok(v) => {
                        ticker.0.lock().await.voice = v;
                        log::info!("voice server back");
                    }
                    Err(e) => {
                        log::error!("voice server: {e:#}");
                        next_try = Instant::now() + Duration::from_secs(30);
                    }
                }
            }
        }
    });

    let players = tokio::net::TcpListener::bind(("0.0.0.0", BOX_PORT)).await.with_context(|| format!("port {BOX_PORT} is taken: is another box running?"))?;
    log::info!("players connect on port {BOX_PORT}");

    let info = BoxInfo { cafe, port: BOX_PORT, protocol: PROTOCOL, version: env!("CARGO_PKG_VERSION").into() };
    tokio::spawn(async move {
        if let Err(e) = discover::answer(info).await {
            log::error!("players cannot find the box by themselves: {e}");
        }
    });
    let player_app = player_routes(hub.clone());
    let p = tokio::spawn(async move { axum::serve(players, player_app).await });

    // the owner screen: this PC only, or the café's network too; listens
    // again whenever the owner changes that
    let owner = owner::Owner::new(hub.clone(), owner_key);
    let first = tokio::sync::oneshot::channel::<Result<()>>();
    let o = tokio::spawn(owner_screen(owner, first.0));
    first.1.await.unwrap_or(Ok(()))?;
    if !a.no_browser {
        open_browser(&format!("http://127.0.0.1:{OWNER_PORT}/"));
    }
    tokio::select! {
        r = p => log::error!("player door closed: {r:?}"),
        r = o => log::error!("owner screen closed: {r:?}"),
        _ = stop => log::info!("closing"),
    }
    // the voice server ends with the box
    hub.0.lock().await.voice = voice::Server::none(keys);
    Ok(())
}

async fn owner_screen(owner: owner::Owner, first: tokio::sync::oneshot::Sender<Result<()>>) {
    let mut first = Some(first);
    loop {
        let lan = owner.lan().await;
        let host = if lan { "0.0.0.0" } else { "127.0.0.1" };
        match tokio::net::TcpListener::bind((host, OWNER_PORT)).await {
            Ok(l) => {
                if let Some(f) = first.take() {
                    let _ = f.send(Ok(()));
                }
                if lan {
                    let urls: Vec<String> = owner::lan_addresses().iter().map(|ip| format!("http://{ip}:{OWNER_PORT}")).collect();
                    log::info!("owner screen: http://127.0.0.1:{OWNER_PORT} and, with the password, {}", urls.join(", "));
                } else {
                    log::info!("owner screen: http://127.0.0.1:{OWNER_PORT} (this PC only)");
                }
                let app = owner::routes(owner.clone()).into_make_service_with_connect_info::<SocketAddr>();
                tokio::select! {
                    r = axum::serve(l, app) => log::error!("owner screen stopped: {r:?}"),
                    _ = owner.door.rebind.notified() => log::info!("owner screen: listening again"),
                }
            }
            Err(e) => {
                if let Some(f) = first.take() {
                    let _ = f.send(Err(anyhow::anyhow!("port {OWNER_PORT} is taken: {e}")));
                    return;
                }
                log::error!("owner screen: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Windows: the box as a service that Windows starts with the PC
#[cfg(windows)]
mod service {
    use super::{run, start_log, Args};
    use std::ffi::OsString;
    use std::sync::OnceLock;
    use std::time::Duration;
    use windows_service::service::{ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType};
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::{define_windows_service, service_dispatcher};

    pub const NAME: &str = "ZrzurCafeBox";
    static ARGS: OnceLock<Args> = OnceLock::new();

    define_windows_service!(ffi_main, service_main);

    pub fn start(a: Args) -> anyhow::Result<()> {
        let mut a = a;
        if a.log.is_none() {
            a.log = Some(a.data.join("box.log"));
        }
        let _ = ARGS.set(a);
        service_dispatcher::start(NAME, ffi_main)?;
        Ok(())
    }

    fn service_main(_: Vec<OsString>) {
        let a = ARGS.get().cloned().expect("arguments");
        start_log(a.log.as_ref());
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let tx = std::sync::Mutex::new(Some(tx));
        let handler = move |c| match c {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                if let Some(t) = tx.lock().ok().and_then(|mut t| t.take()) {
                    let _ = t.send(());
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        };
        let Ok(status) = service_control_handler::register(NAME, handler) else { return };
        let set = |state, accept, code: u32| {
            let _ = status.set_service_status(ServiceStatus {
                service_type: ServiceType::OWN_PROCESS,
                current_state: state,
                controls_accepted: accept,
                exit_code: ServiceExitCode::Win32(code),
                checkpoint: 0,
                wait_hint: Duration::from_secs(10),
                process_id: None,
            });
        };
        set(ServiceState::Running, ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN, 0);
        let result = tokio::runtime::Runtime::new().map_err(anyhow::Error::from).and_then(|rt| {
            rt.block_on(run(a, async {
                let _ = rx.await;
            }))
        });
        if let Err(e) = &result {
            log::error!("the box stopped: {e:#}");
        }
        // a failure makes Windows start it again (the installer sets that up)
        set(ServiceState::Stopped, ServiceControlAccept::empty(), if result.is_ok() { 0 } else { 1 });
    }
}
