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
        fs::{MetadataExt, PermissionsExt},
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

/// Refuse a socket directory another user could traverse or plant a socket in: it must be
/// owned by this user and accessible only to them (`$XDG_RUNTIME_DIR` is 0700; `/tmp` is refused).
fn check_parent(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let meta = std::fs::metadata(parent)?;

    if meta.uid() != stilra_sys::peercred::effective_uid() || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not a private directory", parent.display()),
        ));
    }

    Ok(())
}

/// Accept one peer of the same user; a connection from another uid is dropped unanswered.
/// `Ok(None)` when no peer is waiting.
pub fn accept_owner(listener: &UnixListener) -> io::Result<Option<UnixStream>> {
    loop {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(error) => return Err(error),
        };

        if stilra_sys::peercred::peer_credentials(&stream)
            .is_ok_and(|peer| peer.uid == stilra_sys::peercred::effective_uid())
        {
            return Ok(Some(stream));
        }
    }
}

/// Bind a nonblocking, owner-only stream listener at `path`, in a private directory.
pub fn bind_stream(path: &Path) -> io::Result<UnixListener> {
    check_parent(path)?;
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;

    Ok(listener)
}

/// Bind a nonblocking, owner-only datagram socket at `path`, in a private directory.
pub fn bind_datagram(path: &Path) -> io::Result<UnixDatagram> {
    check_parent(path)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Named risk: another local user planting or connecting to a private socket.
    #[test]
    fn sockets_need_a_private_directory_and_are_owner_only() {
        let dir =
            std::env::temp_dir().join(format!("stilra-private-socket-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let error = bind_stream(&dir.join("a")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(bind_datagram(&dir.join("b")).is_err());

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            bind_stream(&dir.join("a")).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            bind_datagram(&dir.join("b")).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let listener = bind_stream(&dir.join("a")).unwrap();
        let mode = std::fs::metadata(dir.join("a"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);

        let _client = UnixStream::connect(dir.join("a")).unwrap();
        assert!(accept_owner(&listener).unwrap().is_some());
        assert!(accept_owner(&listener).unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
