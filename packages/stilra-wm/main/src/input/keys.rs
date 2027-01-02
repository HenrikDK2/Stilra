//! Where a backend key enters and what an input reset releases.
use crate::capture::share::shortcuts::PortalShortcuts as _;
use crate::drag::preview::DragPreviewState as _;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::input::input_devices::lifecycle::DeviceLifecycleState as _;
use crate::input::key_delivery::KeyDeliveryState as _;
use crate::input::keymap::KeymapStateApi as _;
use crate::input::ownership::OwnershipState as _;
use crate::input::virtual_input::VirtualInputState as _;
use crate::input::{KeyRoute, PassState as _, ownership};
use crate::state::State;
use crate::window_management::overview::OverviewControlState as _;

pub trait KeyEntryState {
    fn reset_input(&mut self);

    fn key(&mut self, time: u32, key: u32, down: bool);

    fn set_num_lock(&mut self, enabled: bool);

    fn key_from_device(
        &mut self,
        event: (u32, u32, bool),
        id: wm_core::trace::InputId,
        source: Option<u64>,
        num_lock: Option<bool>,
    );
}

impl KeyEntryState for State {
    fn reset_input(&mut self) {
        let seen = self.session.idle.input_seen;
        let locked = self.seat.mods[2];
        self.cancel_input_drag();
        self.finish_overview(true);
        // Queued keys have not reached Xwayland. Drop them before releasing
        // actual delivered holds, while retaining the focus acknowledgement.
        let pending = self.x.focus.window;
        let generation = self.x.focus.generation();
        self.discard_xkeys();
        self.x.focus.finish();
        self.retire_sources(0, |_| true);
        self.release_delivered_keys();
        self.refresh_virtual_input(ownership::Refresh::Lock);
        self.reset_input_devices();

        if self.seat.routes.contains(&KeyRoute::Pass) {
            for i in 0..self.seat.pressed.len() {
                if self.seat.routes[i] == KeyRoute::Pass {
                    self.release_pass(0, i as u32, self.seat.mods);
                }
            }
        }

        self.portal_shortcuts_release_all();
        self.seat.pressed.fill(false);
        self.seat.routes.fill(KeyRoute::Focus);

        // Caps Lock is a toggle, not a held key: it survives the reset.
        self.modifiers([0, 0, locked, 0]);
        self.update_tile_preview_key();
        if self.x.focus.generation() == generation && self.x.focus.window.is_none() {
            self.x.focus.window = pending;
        }
        self.session.idle.input_seen = seen;
    }

    fn key(&mut self, time: u32, key: u32, down: bool) {
        let id = self.trace.next_input_id();
        self.key_from_device((time, key, down), id, None, None);
    }

    fn set_num_lock(&mut self, enabled: bool) {
        if self.consent.share.shortcuts.num_lock_led == Some(enabled) {
            return;
        }

        self.consent.share.shortcuts.num_lock_led = Some(enabled);
        self.modifiers(self.seat.mods);
    }

    fn key_from_device(
        &mut self,
        event: (u32, u32, bool),
        id: wm_core::trace::InputId,
        source: Option<u64>,
        num_lock: Option<bool>,
    ) {
        self.source_key(event, ownership::Source::Backend, (id, source), num_lock);
    }
}
