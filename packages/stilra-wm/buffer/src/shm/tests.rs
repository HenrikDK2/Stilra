use super::*;
use std::os::unix::net::UnixStream;
use wayland_server::{Client, Display};

/// A connected client for the buffer budget; it lives as long as the display.
pub(super) fn client(display: &Display<()>) -> Client {
    let (server, _client) = UnixStream::pair().unwrap();
    display
        .handle()
        .insert_client(server, Arc::new(()))
        .unwrap()
}
