//! Connect to the Xwayland display reserved by a private benchmark session.
use std::{fs, os::unix::net::UnixStream, path::Path};
use stilra_x11::{Connection, Packet};

const COOKIE_LENGTH: usize = 16;

/// Find the display number of the private X server started by wm `pid`.
pub(super) fn private_display(runtime: &str, pid: u32) -> crate::Result<u16> {
    let suffix = format!("-{pid}.auth");
    let display = fs::read_dir(runtime)?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let name = entry.file_name();
            name.to_str()?
                .strip_prefix("wm-X")?
                .strip_suffix(&suffix)?
                .parse::<u16>()
                .ok()
        })
        .ok_or("no private X authority")?;

    let lock_owner = fs::read_to_string(format!("/tmp/.X{display}-lock"))?;

    if display == 0 || lock_owner.trim() != pid.to_string() {
        return Err("display does not belong to this wm".into());
    }

    Ok(display)
}

pub(super) fn read_cookie(runtime: &str, display: u16, pid: u32) -> crate::Result<Vec<u8>> {
    let authority = fs::read(Path::new(runtime).join(format!("wm-X{display}-{pid}.auth")))?;
    let cookie_start = authority
        .len()
        .checked_sub(COOKIE_LENGTH)
        .ok_or("invalid authority")?;
    let cookie = authority.get(cookie_start..).ok_or("invalid cookie")?;

    Ok(cookie.to_vec())
}

/// Connect and wait for the server setup to finish.
pub(super) fn connect(display: u16, cookie: &[u8]) -> crate::Result<(Connection, UnixStream)> {
    let socket = UnixStream::connect(format!("/tmp/.X11-unix/X{display}"))?;
    let raw_stream = socket.try_clone()?;
    let mut conn = Connection::new(socket, Some(cookie))?;
    raw_stream.set_nonblocking(false)?;
    conn.flush()?;

    loop {
        conn.read()?;

        if matches!(conn.next_packet()?, Some(Packet::Ready)) {
            return Ok((conn, raw_stream));
        }
    }
}
