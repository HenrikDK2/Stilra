//! The Wayland listening socket; a panic removes it and its lock file.

use std::{ffi::OsStr, path::PathBuf};
use wayland_server::ListeningSocket;

/// Accepts every waiting client on `socket` into the display.
pub fn accept_clients(
    socket: &ListeningSocket,
    policy: &crate::capture::policy::Policy,
    handle: &mut wayland_server::DisplayHandle,
) -> Result<(), Box<dyn std::error::Error>> {
    while let Some(client) = socket.accept()? {
        let origin = crate::capture::policy::Origin::new(&client, policy);
        handle.insert_client(client, std::sync::Arc::new(origin))?;
    }

    Ok(())
}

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
