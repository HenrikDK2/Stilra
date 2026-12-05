//! Socket guard for clients that operate on explicitly selected test sessions.
use std::{
    env, fs,
    os::unix::{fs::MetadataExt, net::UnixStream},
    path::PathBuf,
};

use wayland_client::Connection;

/// Open the configured private compositor socket.
///
/// Rejects canonical `/run/user/<owner>/wayland-*` paths even when reached
/// through a symbolic link. Only the explicitly selected socket is opened.
pub fn connect_private_display() -> Result<Connection, Box<dyn std::error::Error>> {
    let runtime = PathBuf::from(env::var("XDG_RUNTIME_DIR")?);
    let path = runtime.join(env::var("WAYLAND_DISPLAY")?).canonicalize()?;
    let owner = fs::metadata(&path)?.uid();
    let host_runtime = PathBuf::from(format!("/run/user/{owner}"));
    let is_host_socket = path.parent() == Some(&host_runtime)
        && path
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"wayland-"));

    if is_host_socket {
        return Err("select a private compositor socket".into());
    }

    Ok(Connection::from_socket(UnixStream::connect(path)?)?)
}
