//! `stilra-greeter --backdrop-service`: keeps the wallpaper frame each session last showed, for
//! the login screen. It runs as the greeter user, so only the greeter reads what it stores.
//! Any local account may publish; the peer's credentials name the account.

use std::{fs, io, sync::Arc};
use stilra_image::published;

pub(super) fn run() -> io::Result<()> {
    let socket = published::socket();
    let directory = published::directory()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no state directory"))?;

    match fs::remove_file(&socket) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }

    published::sweep(&directory);
    let listener = stilra_os_api::private_socket::bind_public_stream(&socket)?;
    stilra_log::info!("app", path = socket, "backdrop service ready");
    let report: published::Report =
        Arc::new(|error| stilra_log::warn!("app", "backdrop refused: {error}"));
    published::serve(&listener, &directory, &report);

    Ok(())
}
