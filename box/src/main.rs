//! `zrzur-cafe-box [--data <folder>] [--livekit <path>] [--no-voice]`
//!
//! Starts everything a café needs: the players' door (port 47801), the
//! answer to players looking for the box (UDP 47800), the voice server
//! (7880, 7881, UDP 50000-50200) and the owner screen on this PC only
//! (http://127.0.0.1:47802, opened in the browser on start).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "console")]

use anyhow::{Context, Result};
use std::path::PathBuf;
use zrzur_cafe_box::{db::Db, discover, hub::Hub, owner, player_routes, voice};
use zrzur_cafe_proto::{BoxInfo, BOX_PORT, OWNER_PORT, PROTOCOL};

struct Args {
    data: PathBuf,
    livekit: Option<PathBuf>,
    no_voice: bool,
    no_browser: bool,
}

fn args() -> Args {
    let mut a = Args { data: default_data(), livekit: None, no_voice: false, no_browser: false };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--data" => a.data = it.next().map(PathBuf::from).unwrap_or(a.data),
            "--livekit" => a.livekit = it.next().map(PathBuf::from),
            "--no-voice" => a.no_voice = true,
            "--no-browser" => a.no_browser = true,
            "--help" | "-h" => {
                println!("zrzur-cafe-box [--data <folder>] [--livekit <livekit-server path>] [--no-voice] [--no-browser]");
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

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let a = args();
    std::fs::create_dir_all(&a.data).with_context(|| format!("make {}", a.data.display()))?;
    let db = Db::open(&a.data.join("cafe.db"))?;
    let cafe = db.setting("cafe")?.unwrap_or_else(|| "Zrzur Café".to_string());
    let keys = voice::Keys {
        key: db.setting_or("voice_key", || format!("CAFE{}", &zrzur_cafe_box::db::new_token()[..8]))?,
        secret: db.setting_or("voice_secret", zrzur_cafe_box::db::new_token)?,
    };
    let owner_key = zrzur_cafe_box::db::new_token();

    let voice_server = if a.no_voice {
        voice::Server::none(keys)
    } else {
        match voice::find_binary(a.livekit.clone()) {
            Some(bin) => match voice::Server::start(&bin, &a.data, keys.clone()).await {
                Ok(s) => {
                    log::info!("voice server on port {}", voice::VOICE_PORT);
                    s
                }
                Err(e) => {
                    log::error!("voice is off: {e:#}");
                    voice::Server::none(keys)
                }
            },
            None => {
                log::error!("voice is off: livekit-server not found next to the box (or give --livekit)");
                voice::Server::none(keys)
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
    // player rooms left empty close by themselves
    let ticker = hub.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            every.tick().await;
            ticker.tick().await;
        }
    });

    let players = tokio::net::TcpListener::bind(("0.0.0.0", BOX_PORT)).await.with_context(|| format!("port {BOX_PORT} is taken: is another box running?"))?;
    let owners = tokio::net::TcpListener::bind(("127.0.0.1", OWNER_PORT)).await.with_context(|| format!("port {OWNER_PORT} is taken"))?;
    log::info!("players connect on port {BOX_PORT}; owner screen http://127.0.0.1:{OWNER_PORT}");

    let info = BoxInfo { cafe, port: BOX_PORT, protocol: PROTOCOL, version: env!("CARGO_PKG_VERSION").into() };
    tokio::spawn(async move {
        if let Err(e) = discover::answer(info).await {
            log::error!("players cannot find the box by themselves: {e}");
        }
    });
    let player_app = player_routes(hub.clone());
    let owner_app = owner::routes(owner::Owner { hub: hub.clone(), key: owner_key });
    let p = tokio::spawn(async move { axum::serve(players, player_app).await });
    let o = tokio::spawn(async move { axum::serve(owners, owner_app).await });
    if !a.no_browser {
        open_browser(&format!("http://127.0.0.1:{OWNER_PORT}/"));
    }
    tokio::select! {
        r = p => log::error!("player door closed: {r:?}"),
        r = o => log::error!("owner screen closed: {r:?}"),
        _ = tokio::signal::ctrl_c() => log::info!("closing"),
    }
    Ok(())
}
