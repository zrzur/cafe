//! Players find the box by themselves: they shout [`DISCOVER_ASK`] to the
//! whole network (UDP broadcast); the box answers who it is.

use tokio::net::UdpSocket;
use zrzur_cafe_proto::{BoxInfo, DISCOVER_ASK, DISCOVER_PORT};

pub async fn answer(info: BoxInfo) -> anyhow::Result<()> {
    answer_on(DISCOVER_PORT, info).await
}

pub async fn answer_on(port: u16, info: BoxInfo) -> anyhow::Result<()> {
    let sock = UdpSocket::bind(("0.0.0.0", port)).await?;
    let reply = serde_json::to_vec(&info)?;
    let mut buf = [0u8; 64];
    loop {
        let (n, from) = match sock.recv_from(&mut buf).await {
            Ok(x) => x,
            // Windows reports an unreachable earlier reply as an error here
            Err(e) => {
                log::debug!("discover: {e}");
                continue;
            }
        };
        if &buf[..n] == DISCOVER_ASK {
            let _ = sock.send_to(&reply, from).await;
        }
    }
}
