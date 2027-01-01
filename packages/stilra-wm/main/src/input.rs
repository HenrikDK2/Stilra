use crate::capture::share::shortcuts::PortalShortcuts as _;
use crate::drag::tile::DragTileState as _;
use crate::handlers::input_method::SeatInputMethodState as _;
use crate::handlers::selection::data_control::focus::ClipboardFocusState as _;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::selection::primary_selection::PrimaryControlState as _;
use crate::handlers::shell::xdg_dialog::DialogState as _;
use crate::input::input_devices::lifecycle::DeviceLifecycleState as _;
use crate::input::key_delivery::KeyDeliveryState as _;
use crate::input::keymap::{KeymapStateApi as _, KeymapStateParent as _};
use crate::input::ownership::OwnershipState as _;
use crate::input::virtual_input::VirtualInputState as _;
use crate::profile::surfaces::ProfileSurfacesState as _;
use crate::state::contracts::SeatInputLockState as _;
use crate::window_management::overview::OverviewControlState as _;
pub(crate) mod caps;
pub(crate) mod commands;
pub(crate) use wm_input::cursor_theme;
pub(crate) mod input_devices;
pub(crate) mod key_delivery;
mod key_event;
use key_event::KeyDispatch;
pub(crate) mod keymap;
#[cfg(feature = "unit-tests")]
pub(crate) use keymap::sealed_us_keymap;
pub(crate) mod layouts;
pub(crate) mod ownership;
mod pass;
pub(crate) mod pointer;
pub(crate) mod pointer_gestures;
pub(crate) mod virtual_input;
use crate::state::State;
use crate::trace::Event;
use wayland_server::protocol::wl_keyboard::WlKeyboard;
use wm_input::keyboard::KeyLane;
use wm_input::route::KeyEvent;

use wm_core::config::Combo;
pub(crate) use wm_input::NUM_LOCK_MODIFIER;
pub use wm_input::keyboard::release_window;
pub use wm_input::{KeyRoute, Keyboard};

/// Pass routing, implemented in `pass`.
trait PassState {
    fn release_pass(&mut self, time: u32, key: u32, before: [u32; 4]);

    fn pass_press(&mut self, time: u32, combo: Combo, bound: bool, before: [u32; 4]) -> bool;
}

pub trait FocusStateApi {
    fn change_focus(&mut self, id: Option<u32>);

    fn reset_input(&mut self);

    fn key(&mut self, time: u32, key: u32, down: bool);
}

impl FocusStateApi for State {
    fn change_focus(&mut self, id: Option<u32>) {
        // A window with a modal dialog hands its keyboard to the dialog.
        let id = id.map(|id| self.modal_child(id).unwrap_or(id));
        let target = id.and_then(|id| self.surfaces.iter().find(|s| s.id == id));

        if target.map(|s| &s.obj) == self.focused.as_ref() {
            return;
        }

        let next = target.map(|s| s.obj.clone());

        self.consent.share.shortcuts.leaving_focus(next.as_ref());
        self.seat.handlers.recorder.leave();
        self.profile_focus_change(id);
        self.shell.foreign.changed();
        self.panel.dirty = true;
        let x_window = target.and_then(|s| s.x.window);
        self.change_xfocus(x_window);
        self.serial = self.serial.wrapping_add(1);
        wm_input::keyboard::move_focus(
            &mut self.seat.keyboards,
            self.serial,
            self.seat.mods,
            self.focused.as_ref(),
            next.as_ref(),
        );
        self.x.windows_changed = true;
        self.focused = next;
        self.input_lock_focus();
        self.ime_focus();
        self.clipboard_focus();
        self.primary_focus();
        self.trace
            .push(Event::Number("focus", id.unwrap_or(0).into()));
    }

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
}

pub(crate) trait FocusState {
    fn set_num_lock(&mut self, enabled: bool);

    fn key_from_device(
        &mut self,
        event: (u32, u32, bool),
        id: wm_core::trace::InputId,
        source: Option<u64>,
        num_lock: Option<bool>,
    );
}

impl FocusState for State {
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

trait FocusStateLocal {
    /// Recomputes the depressed modifier mask when `key` is a modifier key.
    fn update_modifiers(&mut self, key: u32);
}

impl FocusStateLocal for State {
    fn update_modifiers(&mut self, key: u32) {
        if let Some(mods) = self.seat.held_modifiers(key) {
            self.commit_modifiers(mods);
        }

        if self.seat.keys.tile_drag_key == Some(key) {
            self.update_tile_preview_key();
        }

        if let Some(mods) = self.seat.caps_toggled(key) {
            self.commit_modifiers(mods);
        }
    }
}
