//! A bus peer that sends prepared bytes.
use std::os::linux::net::SocketAddrExt;
use std::{
    io::{Read, Write},
    os::unix::net::{SocketAddr, UnixListener, UnixStream},
    thread,
};

/// Accept one client, complete SASL, then send `frames`.
pub fn scripted_peer(name: &str, frames: Vec<Vec<u8>>) -> thread::JoinHandle<()> {
    let listener = UnixListener::bind_addr(&SocketAddr::from_abstract_name(name).unwrap()).unwrap();

    thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut seen = Vec::new();
        let mut chunk = [0; 4096];

        let mut read_until = |socket: &mut UnixStream, end: &[u8]| {
            while !seen.windows(end.len()).any(|window| window == end) {
                let count = socket.read(&mut chunk).unwrap();
                assert_ne!(count, 0);
                seen.extend_from_slice(&chunk[..count]);
            }
        };

        read_until(&mut socket, b"\r\n");
        socket
            .write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
            .unwrap();
        read_until(&mut socket, b"BEGIN\r\n");

        for frame in frames {
            socket.write_all(&frame).unwrap();
        }

        // Hold the connection open until the client drops it. One read is not enough: it can
        // return the client's first call, and closing then breaks the client's next write.
        while matches!(socket.read(&mut chunk), Ok(count) if count > 0) {}
    })
}
