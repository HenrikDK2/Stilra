//! Remembers the VPN the user last switched on and brings it back after login.
//!
//! Only the profile UUID is stored (`$XDG_STATE_HOME/stilra/panel-vpn`). A user
//! disconnect clears it, so an explicit "off" survives restarts. Secrets stay with
//! the NetworkManager secret agent and Secret Service.

use crate::System;
use std::{
    io,
    path::{Path, PathBuf},
};
use stilra_os_api::{AtomicWrite, xdg};

/// UUIDs are short; ignore anything larger than a corrupt or hostile file.
const MAX_LEN: usize = 64;
const READ_LIMIT: u64 = (MAX_LEN + 16) as u64;

pub(crate) struct VpnMemory {
    file: Option<PathBuf>,
    uuid: Option<String>,
    /// Set once this bus attachment has decided; later events stay quiet.
    resumed: bool,
}

fn read_uuid(file: &Path) -> Option<String> {
    let bytes = match stilra_sys::fs::read_regular_limited(file, READ_LIMIT) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            stilra_log::warn!("panel-vpn", "failed to read vpn state: {error}");
            return None;
        }
    };

    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => {
            stilra_log::warn!("panel-vpn", "vpn state file is not valid UTF-8: {error}");
            return None;
        }
    };
    let uuid = text.trim();
    (!uuid.is_empty() && uuid.len() <= MAX_LEN).then(|| uuid.to_owned())
}

impl VpnMemory {
    pub(crate) fn load() -> Self {
        let file = xdg::state_home().map(|dir| dir.join("stilra/panel-vpn"));
        let uuid = file.as_deref().and_then(read_uuid);

        Self {
            file,
            uuid,
            resumed: false,
        }
    }

    /// A new bus attachment may resume again (NetworkManager restarted).
    pub(crate) fn rearm(&mut self) {
        self.resumed = false;
    }

    fn remember(&mut self, uuid: Option<&str>) {
        self.resumed = true;
        self.uuid = uuid.map(str::to_owned);

        if let Some(file) = &self.file
            && let Err(error) = AtomicWrite::private(file)
                .without_sync()
                .write(uuid.unwrap_or_default().as_bytes())
        {
            stilra_log::warn!("panel-vpn", "failed to save vpn state: {error}");
        }
    }
}

impl System {
    pub fn toggle_vpn(&mut self, path: &str) -> io::Result<()> {
        let choice = self.network().and_then(|network| {
            let vpn = network.vpns().find(|vpn| vpn.path == path)?;

            Some((vpn.uuid.map(str::to_owned), vpn.active.is_some()))
        });
        self.with_network(|network, bus| network.toggle_vpn(bus, path))?;

        if let Some((uuid, was_active)) = choice {
            self.vpn.remember(uuid.as_deref().filter(|_| !was_active));
        }

        Ok(())
    }

    /// Reconnect the remembered VPN once NetworkManager is online. A VPN already
    /// active (NetworkManager autoconnect or secondaries) is left alone.
    pub(super) fn resume_vpn(&mut self) {
        let Some(uuid) = self.vpn.uuid.clone().filter(|_| !self.vpn.resumed) else {
            return;
        };

        let Some(network) = self.network() else {
            return;
        };

        if !network.online() {
            return;
        }

        let active = network.vpns().any(|vpn| vpn.active.is_some());
        let path = network
            .vpns()
            .find(|vpn| vpn.uuid == Some(uuid.as_str()))
            .map(|vpn| vpn.path.to_owned());

        // Profiles load after the connection state; wait for the remembered one.
        if !active && path.is_none() {
            return;
        }

        self.vpn.resumed = true;

        if let (false, Some(path)) = (active, path)
            && let Err(error) = self.with_network(|network, bus| network.connect_vpn(bus, &path))
        {
            self.last_error = Some(error.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::{READ_LIMIT, read_uuid};
    use std::fs;

    #[test]
    fn read_uuid_accepts_valid_uuid_and_rejects_oversized_files() {
        let dir = std::env::temp_dir().join(format!("stilra-vpn-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let valid = dir.join("valid");
        let huge = dir.join("huge");
        fs::write(&valid, "  12345678-1234-1234-1234-1234567890ab\n").unwrap();
        fs::write(&huge, "x".repeat(READ_LIMIT as usize + 32)).unwrap();

        assert_eq!(
            read_uuid(&valid).as_deref(),
            Some("12345678-1234-1234-1234-1234567890ab")
        );
        assert_eq!(read_uuid(&huge), None);

        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn manual_choice_consumes_startup_attempt_even_without_a_state_file() {
    let mut memory = VpnMemory {
        file: None,
        uuid: None,
        resumed: false,
    };
    for choice in [Some("work"), None] {
        memory.remember(choice);
        assert!(memory.resumed);
        assert_eq!(memory.uuid.as_deref(), choice);
        memory.rearm();
        assert!(!memory.resumed);
    }
}
