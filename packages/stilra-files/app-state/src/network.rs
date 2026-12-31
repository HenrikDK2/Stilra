//! Network dialog, LAN monitor, and local-sharing state wrapper `Network<D>`.

use std::ops::{Deref, DerefMut};

use files_network_ui::mount;
use files_ops::devices::sharing::{Action, Error, Status};
use files_sharing_ui::{Here, Owners};
use stilra_app::system_bus::SystemHandle;

pub struct ShareReply {
    pub refresh_mounts: bool,
    pub redraw: bool,
    pub follow: Option<Action>,
}

pub struct Network<D: 'static> {
    pub ui: files_network_ui::Network,
    pub service: Option<SystemHandle<'static, D, mount::MountService>>,
    pub lan: Option<SystemHandle<'static, D, stilra_network_client::Network>>,
    pub owners: Option<Owners>,
}

impl<D: 'static> Default for Network<D> {
    fn default() -> Self {
        Self {
            ui: files_network_ui::Network::default(),
            service: None,
            lan: None,
            owners: None,
        }
    }
}

impl<D: 'static> Deref for Network<D> {
    type Target = files_network_ui::Network;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.ui
    }
}

impl<D: 'static> DerefMut for Network<D> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ui
    }
}

impl<D: 'static> Drop for Network<D> {
    fn drop(&mut self) {
        if let Some(service) = &self.service
            && let Err(error) = service.command(|mount, bus| mount.cancel(bus, self.ui.token))
        {
            stilra_log::info!("network", "mount cancel on drop failed: {error}");
        }
    }
}

impl<D: 'static> Network<D> {
    pub fn here(&self) -> Option<Here> {
        let link = self.lan.as_ref()?;
        link.state(|manager| Here::find(&manager.active_networks()))
            .flatten()
    }

    /// Subscribe on first use; later opens reuse the same mirror.
    pub fn watch_here(&self) {
        if let Some(link) = &self.lan
            && link.start().is_err()
        {
            stilra_log::info!("network", "NetworkManager is unavailable for sharing");
        }
    }

    pub fn finish_share(
        &mut self,
        token: u64,
        path: &std::path::Path,
        action: &Action,
        result: Result<Status, Error>,
    ) -> ShareReply {
        // Samba may have changed even if confirmation failed or the popover is gone.
        let refresh_mounts = matches!(action, Action::Apply { .. });
        let current_token = self.ui.token;
        let dialog = self.ui.active.sharing_mut().filter(|d| {
            current_token == token && d.path == path && d.pending.as_ref() == Some(action)
        });
        let Some(dialog) = dialog else {
            return ShareReply {
                refresh_mounts,
                redraw: false,
                follow: None,
            };
        };
        let follow = dialog.receive(action, result);
        ShareReply {
            refresh_mounts,
            redraw: true,
            follow,
        }
    }
}
