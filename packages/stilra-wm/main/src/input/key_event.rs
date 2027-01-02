//! Key routing after the source has committed local modifier state.
use super::*;
use crate::capture::share::shortcuts::ShortcutOwners as _;
use crate::drag::preview::DragPreviewState as _;
use crate::handlers::seat::input_method::ImeGrab as _;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::shell::xdg_shell::popup::PopupState as _;
use crate::input::KeyRoute;
use crate::input::commands::ActionState as _;
use crate::input::key_delivery::KeyDeliveryStateParent as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::trace::Event;
use crate::window_management::overview::OverviewControlState as _;
use wm_core::config::Combo;
use wm_input::keyboard::KeyLane;
use wm_input::route::KeyEvent;
use wm_links::contracts::SeatInputLockState as _;
use wm_links::shortcuts::PortalShortcuts as _;
use wm_links::xwayland_keys::XKeyState as _;

use wm_core::action::Action;

pub(super) enum KeyDispatch {
    Other,
    Focused,
    FocusHeld,
    Grabbed,
}

pub(super) trait KeyEventStateParent {
    fn dispatch_key(
        &mut self,
        event: KeyEvent,
        lane: KeyLane,
        stamp: (wm_core::trace::InputId, Option<u64>),
    ) -> KeyDispatch;
}

impl KeyEventStateParent for State {
    fn dispatch_key(
        &mut self,
        event: KeyEvent,
        lane: KeyLane,
        (id, source): (wm_core::trace::InputId, Option<u64>),
    ) -> KeyDispatch {
        let KeyEvent {
            time, key, down, ..
        } = event;
        let dispatch = stilra_trace::profile::span!(
            "key-dispatch",
            [
                u64::from(time),
                id.value(),
                u64::from(down),
                source.unwrap_or(0)
            ]
        );

        if let Some(dispatch) = &dispatch {
            self.profile_dispatch_delay(id, dispatch);
        }

        self.trace.key(id, down);
        if lane == KeyLane::Forwarded {
            if !down || !self.dnd_key(key, true) {
                return self.deliver_key(event, lane, id, dispatch.as_ref());
            }
            return KeyDispatch::Other;
        }

        self.pass_xkey(time, key, down);

        if !down {
            return self.release_key(event, id, dispatch.as_ref());
        }
        if self.dnd_key(key, true) {
            return KeyDispatch::Other;
        }
        if self.overview_key(key, true) {
            self.seat.routes[key as usize] = KeyRoute::Binding;
            return KeyDispatch::Other;
        }
        self.press_key(event, id, dispatch.as_ref())
    }
}

trait KeyEventStateLocal {
    fn release_key(
        &mut self,
        event: KeyEvent,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) -> KeyDispatch;

    fn press_key(
        &mut self,
        event: KeyEvent,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) -> KeyDispatch;
}

impl KeyEventStateLocal for State {
    fn release_key(
        &mut self,
        event: KeyEvent,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) -> KeyDispatch {
        let KeyEvent {
            time, key, before, ..
        } = event;
        self.portal_shortcut_release(time, key);
        // An upstream release must reach its IME even while a forwarded copy
        // remains held at the client, or the method cannot forward that release.
        if self.ime_grab_key(time, key, false, before) {
            self.seat.routes[key as usize] = KeyRoute::Focus;
            return KeyDispatch::Grabbed;
        }
        if self.overview_key(key, false) {
            self.seat.routes[key as usize] = KeyRoute::Binding;
            return KeyDispatch::Other;
        }
        match std::mem::take(&mut self.seat.routes[key as usize]) {
            KeyRoute::Binding => {}
            KeyRoute::Pass => self.release_pass(time, key, before),
            KeyRoute::ReloadedFocus | KeyRoute::Focus => {
                return self.deliver_key(event, KeyLane::Seat, id, dispatch);
            }
        }
        KeyDispatch::Other
    }

    fn press_key(
        &mut self,
        event: KeyEvent,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) -> KeyDispatch {
        let KeyEvent {
            time, key, before, ..
        } = event;
        let i = key as usize;
        if key == 1 && self.cancel_tile_preview() {
            self.seat.routes[i] = KeyRoute::Binding;
            return KeyDispatch::Other;
        }

        let combo = Combo {
            modifiers: wm_core::keymap::Mods::from_xkb(self.seat.mods[0]),
            key,
        };

        // A shortcut inhibitor on the focused surface takes every key, global keys included,
        // except the capture kill switches and the lock. The lock screen takes all but the
        // layout switch (`State::execute`).
        let shortcuts = !self.shortcuts_inhibited();
        let action = self
            .seat
            .keys
            .action(self.seat.binding(), combo)
            .filter(|action| {
                shortcuts
                    || self.inhibitor_only() && action.survives_inhibitor()
                    || self.session.lock.locked() && *action == Action::NextKeyboardLayout
            });
        if self.seat.routes[i] == KeyRoute::Pass
            || (shortcuts
                && !self.seat.keys.pass.is_empty()
                && self.pass_press(time, combo, action.is_some(), before))
        {
            self.seat.routes[i] = KeyRoute::Pass;
            return KeyDispatch::Other;
        }

        if key == 1 && self.dismiss_innermost_popup() {
            self.seat.routes[i] = KeyRoute::Binding;
            return KeyDispatch::Other;
        }

        if let Some(action) = action {
            self.seat.routes[i] = KeyRoute::Binding;
            self.focus_by_keyboard();
            self.execute(action);
            self.focus_by_other();
            self.trace.push(Event::Action(action.name()));
            return KeyDispatch::Other;
        }

        // No wm action: a portal GlobalShortcuts trigger may own the combo.
        if shortcuts && self.global_shortcut_press(time, combo) {
            self.seat.routes[i] = KeyRoute::Binding;
            return KeyDispatch::Other;
        }

        // An input method with a keyboard grab takes the key instead of the focused client.
        if self.ime_grab_key(time, key, true, before) {
            return KeyDispatch::Grabbed;
        }

        if shortcuts {
            self.focused_shortcut_key(time, combo);
        }
        self.deliver_key(event, KeyLane::Seat, id, dispatch)
    }
}
