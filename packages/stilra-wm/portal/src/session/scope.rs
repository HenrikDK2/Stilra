//! Move a wm-launched app into its systemd scope so portals can identify it.
use std::io;
use wm_portal_core::bus::{Awaiting, Bus};

pub fn request(bus: &mut Bus, pid: u32, desktop_id: &str) -> io::Result<()> {
    if let Some((unit, start)) = stilra_desktop::scope::request(pid, desktop_id)? {
        bus.call(start, Awaiting::Scope { unit })?;
    }

    Ok(())
}
