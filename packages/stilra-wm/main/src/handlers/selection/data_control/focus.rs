//! Offers the clipboard to the focused client's data devices, after either side changed it.
use super::types::OwnerData as _;
use crate::state::State;
use wayland_server::Resource;
use wayland_server::protocol::{wl_data_device::WlDataDevice, wl_data_offer};
use wm_shell_model::selection::{Clipboard, Owner};

/// The data of a `wl_data_offer`.
pub(crate) struct Offer {
    pub(crate) owner: Option<Owner>,
    pub(crate) generation: u64,
}

/// The clipboard behaviour that creates protocol objects or reads their user data.
pub(crate) trait ClipboardData {
    /// Native text that X clients can request, excluding text imported from X itself.
    fn native_text(&self) -> Option<(Owner, String)>;
    fn offer(&self, dev: &WlDataDevice);
}

impl ClipboardData for Clipboard {
    fn native_text(&self) -> Option<(Owner, String)> {
        let owner = self.owner()?;
        if matches!(owner, Owner::XText(_)) {
            return None;
        }
        let mimes = owner.mimes();
        let mime = ["text/plain;charset=utf-8", "text/plain"]
            .into_iter()
            .find(|t| mimes.iter().any(|m| m == t))?;

        Some((owner, mime.to_owned()))
    }

    fn offer(&self, dev: &WlDataDevice) {
        let Some(owner) = self.owner() else {
            dev.selection(None);
            return;
        };

        let (Some(client), Some(handle)) = (dev.client(), dev.handle().upgrade()) else {
            return;
        };

        if let Ok(offer) = client.create_resource::<wl_data_offer::WlDataOffer, _, State>(
            &handle.into(),
            dev.version(),
            Offer {
                owner: Some(owner.clone()),
                generation: self.generation(),
            },
        ) {
            dev.data_offer(&offer);

            for mime in owner.mimes() {
                offer.offer(mime)
            }

            dev.selection(Some(&offer))
        }
    }
}

pub(crate) trait ClipboardFocusState {
    /// Offers the current selection to the focused client's devices.
    fn clipboard_focus(&mut self);
}

impl ClipboardFocusState for State {
    fn clipboard_focus(&mut self) {
        self.selection.clipboard.next_generation();
        let locked = self.session.lock.locked();

        for d in &self.selection.clipboard.devices {
            if !d.is_alive() {
                continue;
            }

            if locked {
                d.selection(None);
            } else if self
                .focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&d.id()))
            {
                self.selection.clipboard.offer(d);
            }
        }
    }
}
