//! Finding the café box and talking to it.

use futures_util::{SinkExt, StreamExt};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use zrzur_cafe_proto::{BoxInfo, ToBox, ToPlayer, BOX_PORT, DISCOVER_ASK, DISCOVER_PORT, PROTOCOL};

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub info: BoxInfo,
    /// host:port of the box
    pub addr: String,
}

/// Ask the whole network (and this PC) who is a café box; answers within `wait`
pub async fn discover(wait: Duration) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", 0)).await else { return out };
    let _ = sock.set_broadcast(true);
    for to in [SocketAddr::from(([255, 255, 255, 255], DISCOVER_PORT)), SocketAddr::from(([127, 0, 0, 1], DISCOVER_PORT))] {
        let _ = sock.send_to(DISCOVER_ASK, to).await;
    }
    let deadline = tokio::time::Instant::now() + wait;
    let mut buf = [0u8; 1024];
    while let Ok(Ok((n, from))) = tokio::time::timeout_at(deadline, sock.recv_from(&mut buf)).await {
        let Ok(info) = serde_json::from_slice::<BoxInfo>(&buf[..n]) else { continue };
        if info.protocol != PROTOCOL {
            continue;
        }
        let addr = format!("{}:{}", from.ip(), info.port);
        // the same box answers on loopback and on the network: keep one
        if !out.iter().any(|f| f.info.cafe == info.cafe && f.info.port == info.port && (f.addr == addr || from.ip().is_loopback())) {
            out.push(Found { info, addr });
        }
    }
    out
}

/// "192.168.1.10" or "box:47801" → host:port
pub fn normalize(addr: &str) -> String {
    let a = addr.trim().trim_start_matches("ws://").trim_end_matches('/');
    if a.rsplit_once(':').map(|(_, p)| p.parse::<u16>().is_ok()).unwrap_or(false) {
        a.to_string()
    } else {
        format!("{a}:{BOX_PORT}")
    }
}

pub fn host_of(addr: &str) -> String {
    addr.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or_else(|| addr.to_string())
}

pub enum Event {
    Up,
    From(ToPlayer),
    Down,
}

/// One connection to the box: messages in through `events`, out through the
/// returned sender. Ends (with `Down`) when the box goes away.
pub async fn connect(addr: &str, pc: String, events: mpsc::UnboundedSender<Event>) -> anyhow::Result<mpsc::UnboundedSender<ToBox>> {
    let url = format!("ws://{addr}/ws");
    let (ws, _) = tokio::time::timeout(Duration::from_secs(4), tokio_tungstenite::connect_async(&url)).await??;
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<ToBox>();
    let _ = tx.send(ToBox::Hello { protocol: PROTOCOL, pc });
    let _ = events.send(Event::Up);
    let pinger = tx.clone();
    tokio::spawn(async move {
        let mut ping = tokio::time::interval(Duration::from_secs(20));
        loop {
            tokio::select! {
                m = rx.recv() => {
                    let Some(m) = m else { break };
                    let Ok(text) = serde_json::to_string(&m) else { continue };
                    if sink.send(WsMessage::Text(text.into())).await.is_err() { break; }
                }
                _ = ping.tick() => { let _ = pinger.send(ToBox::Ping); }
            }
        }
    });
    tokio::spawn(async move {
        // the box pings back within 20 s; nothing for 45 s means it is gone
        while let Ok(Some(Ok(frame))) = tokio::time::timeout(Duration::from_secs(45), stream.next()).await {
            if let WsMessage::Text(text) = frame {
                match serde_json::from_str::<ToPlayer>(&text) {
                    Ok(m) => {
                        if events.send(Event::From(m)).is_err() {
                            return;
                        }
                    }
                    Err(e) => log::debug!("box said something new: {e}"),
                }
            }
        }
        let _ = events.send(Event::Down);
    });
    Ok(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_the_box_port() {
        assert_eq!(normalize("192.168.1.10"), "192.168.1.10:47801");
        assert_eq!(normalize(" box.local:9000 "), "box.local:9000");
        assert_eq!(normalize("ws://10.0.0.2:47801/"), "10.0.0.2:47801");
        assert_eq!(host_of("10.0.0.2:47801"), "10.0.0.2");
    }
}
