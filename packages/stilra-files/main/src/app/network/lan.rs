//! The local network the computer is on, followed from NetworkManager's
//! signals only while sharing has been opened. No polling.
use stilra_app::{Runtime, system_bus::ServiceEvent};
use stilra_network_client::Network as Manager;

use super::{App, Network, sharing::Here};

impl App {
    pub(in crate::app) fn register_lan(&mut self, runtime: &Runtime<'static, Self>) {
        let Ok(link) = runtime.prepare_service::<Manager>() else {
            return;
        };
        link.on_event(|app, event| {
            let changed = match event {
                ServiceEvent::Message(changed) => changed,
                ServiceEvent::Disconnected(_) | ServiceEvent::Reconnected => true,
                ServiceEvent::BatchComplete => false,
            };
            if changed {
                app.lan_changed();
            }
        });
        self.network.lan = Some(link);
    }

    fn lan_changed(&mut self) {
        if self.network.active.sharing().is_none() {
            return;
        }
        let here = self.network.here();
        if let Some(sharing) = self.network.active.sharing_mut()
            && sharing.set_here(here)
        {
            self.invalidate();
        }
    }
}

impl Network {
    pub(super) fn here(&self) -> Option<Here> {
        let link = self.lan.as_ref()?;
        link.state(|manager| Here::find(&manager.active_networks()))
            .flatten()
    }

    /// Subscribe on first use; later opens reuse the same mirror.
    pub(super) fn watch_here(&self) {
        if let Some(link) = &self.lan
            && link.start().is_err()
        {
            stilra_log::info!("network", "NetworkManager is unavailable for sharing");
        }
    }
}
