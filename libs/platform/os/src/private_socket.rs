//! Framing shared by the private sockets: compositor control (`stilra-ctl`, stream, one
//! request line, `ok`/`err` reply), profile control (datagram, one UTF-8 command) and the app
//! command socket (stream, UTF-8 text until EOF). Transport and reply shape stay per socket;
//! the limits, UTF-8 check, line reading, owner-only bind and reply prefix live here.
//!
//! ```
//! use stilra_os::private_socket::{decode, reply};
//! assert_eq!(decode(b"report", 512).unwrap(), "report");
//! assert!(decode(&[0; 512], 512).is_err());
//! assert_eq!(reply(Err("no".into())), "err no\n");
//! ```

use std::{
    io::{self, BufRead, BufReader, Read},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixDatagram, UnixListener, UnixStream},
    },
    path::Path,
    time::Duration,
};

/// Decode one request; `limit` is the receive buffer size, so a full buffer means truncation.
pub fn decode(bytes: &[u8], limit: usize) -> io::Result<&str> {
    if bytes.len() >= limit {
        return Err(io::Error::other("request too long"));
    }

    std::str::from_utf8(bytes).map_err(io::Error::other)
}

/// One `ok <text>` or `err <text>` reply line.
pub fn reply(result: Result<String, String>) -> String {
    match result {
        Ok(text) => format!("ok {text}\n"),
        Err(text) => format!("err {text}\n"),
    }
}

/// Make a freshly accepted peer blocking with `timeout` on reads and writes.
pub fn bound_peer(stream: &UnixStream, timeout: Duration) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(timeout))?;

    stream.set_write_timeout(Some(timeout))
}

/// Read one request line of at most `limit` bytes from a peer.
pub fn read_line(stream: &UnixStream, limit: u64) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(limit)).read_line(&mut line)?;

    Ok(line)
}

/// Bind a nonblocking, owner-only stream listener at `path`.
pub fn bind_stream(path: &Path) -> io::Result<UnixListener> {
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;

    Ok(listener)
}

/// Bind a nonblocking, owner-only datagram socket at `path`.
pub fn bind_datagram(path: &Path) -> io::Result<UnixDatagram> {
    let socket = UnixDatagram::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    socket.set_nonblocking(true)?;

    Ok(socket)
}

/// Text accumulated until EOF, capped; a peer past the cap is dropped, not truncated.
#[derive(Default)]
pub struct Capped {
    bytes: Vec<u8>,
}

impl Capped {
    /// Append a chunk; false when it would pass `limit`.
    pub fn push(&mut self, chunk: &[u8], limit: usize) -> bool {
        let fits = self.bytes.len() + chunk.len() <= limit;

        if fits {
            self.bytes.extend_from_slice(chunk);
        }

        fits
    }

    /// The text, when it is UTF-8.
    pub fn text(&self) -> Option<String> {
        std::str::from_utf8(&self.bytes).ok().map(str::to_owned)
    }

    pub fn clear(&mut self) {
        self.bytes.clear();
    }
}
