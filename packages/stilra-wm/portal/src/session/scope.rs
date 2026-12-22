//! Move a wm-launched app into its systemd scope so portals can identify it.
use crate::dbus::bus::{Awaiting, Bus};
use std::io;

pub fn request(bus: &mut Bus, pid: u32, desktop_id: &str) -> io::Result<()> {
    if let Some((unit, start)) = stilra_desktop::scope::request(pid, desktop_id)? {
        bus.call(start, Awaiting::Scope { unit })?;
    }

    Ok(())
}
