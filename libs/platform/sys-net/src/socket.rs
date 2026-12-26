//! Validation of sockets received from another process.

use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd},
};

const SOL_SOCKET: i32 = 1;
const SO_TYPE: i32 = 3;
const SO_ACCEPTCONN: i32 = 30;
const SO_DOMAIN: i32 = 39;
const SOCK_STREAM: i32 = 1;
const AF_UNIX: i32 = 1;

unsafe extern "C" {
    fn getsockopt(
        socket: i32,
        level: i32,
        option: i32,
        value: *mut c_void,
        length: *mut u32,
    ) -> i32;
}

/// Whether `socket` is a Unix stream socket already listening for connections.
/// Does not accept a queued connection or alter the socket's flags.
pub fn is_unix_listener(socket: impl AsFd) -> io::Result<bool> {
    for (option, expected) in [
        (SO_DOMAIN, AF_UNIX),
        (SO_TYPE, SOCK_STREAM),
        (SO_ACCEPTCONN, 1),
    ] {
        let mut value = 0i32;
        let mut length = size_of::<i32>() as u32;
        // SAFETY: value and length are live writable scalars of the stated sizes;
        // the descriptor is borrowed for the duration of the call.
        stilra_sys_runtime::syscall::check(unsafe {
            getsockopt(
                socket.as_fd().as_raw_fd(),
                SOL_SOCKET,
                option,
                (&mut value as *mut i32).cast(),
                &mut length,
            )
        })?;

        if length != size_of::<i32>() as u32 || value != expected {
            return Ok(false);
        }
    }

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::{UnixDatagram, UnixStream};

    #[test]
    fn connected_streams_datagrams_and_files_are_not_listeners() {
        let (stream, _peer) = UnixStream::pair().unwrap();
        let (datagram, _peer) = UnixDatagram::pair().unwrap();
        let file = std::fs::File::open("/dev/null").unwrap();

        assert!(!is_unix_listener(stream).unwrap());
        assert!(!is_unix_listener(datagram).unwrap());
        assert!(is_unix_listener(file).is_err());
    }
}
