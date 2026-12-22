//! Verify the portal's D-Bus process descriptor once, then retain only the Wayland connection identity.
//! Window titles, app IDs and X11's _NET_WM_PID are all chosen by clients.
use super::{Combo, Delivery, Shortcuts, State, WmShareV1};
use crate::capture::policy::Origin;
use std::os::fd::{AsRawFd, OwnedFd};
use wayland_server::{Resource, backend::ClientId, protocol::wl_surface::WlSurface};

pub(super) struct Owner {
    pub bind: WmShareV1,
    pub session: String,
    pub client: ClientId,
}

pub(super) fn owns(client: &ClientId, surface: Option<&WlSurface>) -> bool {
    surface
        .and_then(Resource::client)
        .is_some_and(|peer| &peer.id() == client)
}

impl State {
    pub(crate) fn focused_shortcut_key(&mut self, time: u32, combo: Combo) {
        if !self.consent.share.shortcuts.owners.is_empty() {
            self.portal_shortcut_press(time, combo, Delivery::FocusedKey);
        }
    }

    /// The ordinary pointer route has settled and no modal or drag took this press.
    pub(crate) fn focused_shortcut_button(&mut self, time: u32, button: u32) {
        if self.consent.share.shortcuts.owners.is_empty()
            || self.drag.is_some()
            || self.selection.drag_drop.is_some()
            || self.shortcuts_inhibited()
        {
            return;
        }

        let combo = Combo {
            modifiers: wm_core::keymap::Mods::from_xkb(self.seat.mods[0]),
            key: button,
        };
        self.portal_shortcut_press(time, combo, Delivery::FocusedButton);
    }

    fn shortcut_client(&self, process: &OwnedFd) -> Option<ClientId> {
        // fdinfo reports -1 once the process exits, even if its old PID has been
        // reused. Read it before matching the already-connected Wayland clients.
        let info =
            std::fs::read_to_string(format!("/proc/self/fdinfo/{}", process.as_raw_fd())).ok()?;
        let pid = info
            .lines()
            .find_map(|line| line.strip_prefix("Pid:"))?
            .trim()
            .parse::<u32>()
            .ok()?;
        if pid == 0 {
            return None;
        }
        let start = crate::profile::surfaces::owner_start_ticks(pid)?;
        let mut clients = self.surfaces.iter().filter_map(|surface| {
            if !surface.mapped || surface.window.toplevel.is_none() {
                return None;
            }

            let client = surface.obj.client()?;
            let origin = client.get_data::<Origin>()?;
            (origin.pid == Some(pid) && origin.process_start_ticks == Some(start))
                .then(|| client.id())
        });
        let owner = clients.next()?;

        // Refuse ambiguous ownership. Multiple windows of the same client are fine.
        clients.all(|client| client == owner).then_some(owner)
    }

    pub(in super::super) fn identify_shortcut_owner(
        &mut self,
        bind: &WmShareV1,
        session: String,
        process: OwnedFd,
    ) {
        let client = self.shortcut_client(&process);
        let owners = &mut self.consent.share.shortcuts.owners;
        let known = owners
            .iter()
            .find(|owner| &owner.bind == bind && owner.session == session);
        let available = match (known, client) {
            (Some(owner), Some(client)) => owner.client == client,
            (None, Some(client)) => {
                owners.push(Owner {
                    bind: bind.clone(),
                    session: session.clone(),
                    client,
                });
                true
            }
            (_, None) => false,
        };
        bind.shortcut_owner(session, available.into());
    }
}

impl Shortcuts {
    /// Finish push-to-talk when focus leaves. Keep the physical release local without
    /// notifying the app of its timing, even if the user later returns to that app.
    pub(crate) fn leaving_focus(&mut self, next: Option<&WlSurface>) {
        for held in &mut self.held {
            if held
                .owner
                .as_ref()
                .is_some_and(|client| !owns(client, next))
            {
                held.end(0);
            }
        }
    }
}
