//! `inspect`: print the ZeroTier networks this computer has joined. Read-only
//! and without arguments, so polkit allows it without a prompt. No service,
//! no token or a listener root does not own means an empty list.
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
use stilra_samba_admin::{Error, local_api, seen};

const PORT: &str = "/var/lib/zerotier-one/zerotier-one.port";
const TOKEN: &str = "/var/lib/zerotier-one/authtoken.secret";
const REPLY_LIMIT: u64 = 1 << 20;

pub(super) fn run(args: &[String]) -> Result<(), Error> {
    if !args.is_empty() {
        return Err(Error::Invalid);
    }
    let list = networks()
        .map(|body| seen::from_api(&body))
        .unwrap_or_default();
    let text = seen::encode(&list);
    std::io::stdout()
        .write_all(text.as_bytes())
        .map_err(|_| Error::Failed)
}

fn networks() -> Option<Vec<u8>> {
    let port = local_api::port(std::fs::read_to_string(PORT).ok().as_deref());
    let read = |path| std::fs::read_to_string(path).unwrap_or_default();
    let (v4, v6) = (read("/proc/net/tcp"), read("/proc/net/tcp6"));
    local_api::trusted(&[&v4, &v6], port).then_some(())?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).ok()?;
    let (v4, v6) = (read("/proc/net/tcp"), read("/proc/net/tcp6"));
    let local = stream.local_addr().ok()?;
    let peer = stream.peer_addr().ok()?;
    local_api::trusted_peer(&[&v4, &v6], local, peer).then_some(())?;
    let token = std::fs::read_to_string(TOKEN).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let request = format!(
        "GET /network HTTP/1.0\r\nHost: 127.0.0.1\r\nX-ZT1-Auth: {}\r\n\r\n",
        token.trim()
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.take(REPLY_LIMIT).read_to_end(&mut reply).ok()?;
    let split = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&reply[..split]).ok()?;
    head.lines().next()?.contains(" 200 ").then_some(())?;
    Some(reply[split + 4..].to_vec())
}
