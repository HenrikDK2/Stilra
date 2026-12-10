use std::{
    io,
    net::Shutdown,
    os::{fd::AsFd, unix::net::UnixStream},
    sync::OnceLock,
};

// Keep the socket number valid even when another thread is unwinding.
static CONTROL: OnceLock<(u32, UnixStream)> = OnceLock::new();

/// Disconnect the controller so logind restores its VT on exit or a fatal signal.
pub struct ManagedConsole(());

impl ManagedConsole {
    pub fn guard(controller: impl AsFd) -> io::Result<Self> {
        stilra_sys::event::install_fault_handlers(super::emergency_restore)?;
        let socket = UnixStream::from(controller.as_fd().try_clone_to_owned()?);
        CONTROL
            .set((std::process::id(), socket))
            .map_err(|_| io::Error::other("seat restore already installed"))?;

        Ok(Self(()))
    }
}

pub(super) fn restore() {
    if let Some((pid, socket)) = CONTROL.get()
        && *pid == std::process::id()
    {
        // shutdown(2) is async-signal-safe and acts on every copy of the socket.
        let _ = socket.shutdown(Shutdown::Both);
    }
}

impl Drop for ManagedConsole {
    fn drop(&mut self) {
        restore();
    }
}
