//! The Wayland listening socket; a panic removes it and its lock file.

use std::{ffi::OsStr, path::PathBuf};
use wayland_server::ListeningSocket;

/// Binds `name`, else the first free `wayland-N`, in `runtime`.
pub fn bind(
    name: Option<String>,
    runtime: &OsStr,
) -> Result<ListeningSocket, Box<dyn std::error::Error>> {
    let socket = if let Some(n) = name {
        ListeningSocket::bind(n)?
    } else {
        ListeningSocket::bind_auto("wayland", 1..64)?
    };
    let name = socket.socket_name().unwrap();
    let socket_path = PathBuf::from(runtime).join(name);
    let lock_path = socket_path.with_extension("lock");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::remove_file(&socket_path);
        let _ = std::fs::remove_file(&lock_path);
        previous(info);
    }));

    Ok(socket)
}
