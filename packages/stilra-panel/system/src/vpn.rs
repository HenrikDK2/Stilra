//! Remembers the VPN the user last switched on and brings it back after login.
//!
//! Only the profile UUID is stored (`$XDG_STATE_HOME/stilra/panel-vpn`). A user
//! disconnect clears it, so an explicit "off" survives restarts. Secrets stay with
//! the NetworkManager secret agent and Secret Service.

use crate::System;
use std::{fs, io, path::PathBuf};
use stilra_os::{AtomicWrite, xdg};

/// UUIDs are short; ignore anything larger than a corrupt or hostile file.
const MAX_LEN: usize = 64;

pub(crate) struct VpnMemory {
    file: Option<PathBuf>,
    uuid: Option<String>,
    /// Set once this bus attachment has decided; later events stay quiet.
    resumed: bool,
}

impl VpnMemory {
    pub(crate) fn load() -> Self {
        let file = xdg::state_home().map(|dir| dir.join("stilra/panel-vpn"));
        let uuid = file
            .as_deref()
            .and_then(|file| fs::read_to_string(file).ok())
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty() && text.len() <= MAX_LEN);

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
        self.uuid = uuid.map(str::to_owned);

        if let Some(file) = &self.file {
            let _ = AtomicWrite::private(file)
                .without_sync()
                .write(uuid.unwrap_or_default().as_bytes());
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
