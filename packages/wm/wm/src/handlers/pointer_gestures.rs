//! `zwp_pointer_gestures_v1`: swipe, pinch and hold from touchpads.
//!
//! Three- and four-finger horizontal swipes switch workspaces instead of
//! reaching clients, unless `workspace-swipe = no`.

use super::*;
use stilra_input::Event as Input;
use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch,
    zwp_pointer_gesture_swipe_v1 as swipe, zwp_pointer_gestures_v1 as gestures,
};

use wayland_server::protocol::wl_pointer::WlPointer;
use wm_core::action::Action;

/// Finger travel in pixels that switches a workspace.
const SWITCH_PX: f64 = 80.0;

/// Who owns the swipe in progress.
#[derive(Default)]
enum Swipe {
    #[default]
    Idle,
    /// Begun; the first movement decides who gets it.
    Pending(u32),
    Client,
    /// The compositor switches workspaces; `true` once it did.
    Workspace(f64, bool),
}

#[derive(Default)]
pub(crate) struct Gestures {
    swipes: Vec<(WlPointer, swipe::ZwpPointerGestureSwipeV1)>,
    pinches: Vec<(WlPointer, pinch::ZwpPointerGesturePinchV1)>,
    holds: Vec<(WlPointer, hold::ZwpPointerGestureHoldV1)>,
    route: Swipe,
    /// Whether three- and four-finger horizontal swipes switch workspaces.
    pub(crate) workspace_swipe: bool,
}

global!(gestures::ZwpPointerGesturesV1);
requests!(
    gestures::ZwpPointerGesturesV1,
    (),
    |state, _o, req, _ud, init| {
        match req {
            gestures::Request::GetSwipeGesture { id, pointer } => {
                state.gestures.swipes.push((pointer, init.init(id, ())));
            }
            gestures::Request::GetPinchGesture { id, pointer } => {
                state.gestures.pinches.push((pointer, init.init(id, ())));
            }
            gestures::Request::GetHoldGesture { id, pointer } => {
                state.gestures.holds.push((pointer, init.init(id, ())));
            }
            _ => {}
        }
    }
);
requests!(swipe::ZwpPointerGestureSwipeV1);
requests!(pinch::ZwpPointerGesturePinchV1);
requests!(hold::ZwpPointerGestureHoldV1);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, gestures::ZwpPointerGesturesV1, _>(3, ());
}

/// Whether `pointer` belongs to the client of the surface under the pointer.
fn focused(state: &State, pointer: &WlPointer) -> bool {
    pointer.is_alive()
        && state
            .host
            .over
            .as_ref()
            .is_some_and(|over| pointer.id().same_client_as(&over.id()))
}

impl State {
    pub(crate) fn gesture_event(&mut self, time: u32, event: Input) {
        self.serial = self.serial.wrapping_add(1);
        self.gestures.swipes.retain(|(_, g)| g.is_alive());
        self.gestures.pinches.retain(|(_, g)| g.is_alive());
        self.gestures.holds.retain(|(_, g)| g.is_alive());

        match event {
            Input::SwipeBegin { fingers } => self.gestures.route = Swipe::Pending(fingers),
            Input::SwipeUpdate { dx, dy } => self.swipe_update(time, dx, dy),
            Input::SwipeEnd { cancelled } => self.swipe_end(time, cancelled),
            Input::PinchBegin { .. } | Input::PinchUpdate { .. } | Input::PinchEnd { .. } => {
                self.pinch_event(time, event);
            }
            Input::HoldBegin { .. } | Input::HoldEnd { .. } => self.hold_event(time, event),
            _ => {}
        }
    }

    fn swipe_update(&mut self, time: u32, dx: f64, dy: f64) {
        let route = std::mem::take(&mut self.gestures.route);

        self.gestures.route = match route {
            Swipe::Pending(_) if self.gestures.workspace_swipe && dx.abs() > dy.abs() => {
                Swipe::Workspace(0.0, false)
            }
            Swipe::Pending(fingers) => {
                self.swipe_to_clients(|g, serial, surface| g.begin(serial, time, surface, fingers));
                self.swipe_to_clients(|g, _, _| g.update(time, dx, dy));
                Swipe::Client
            }
            Swipe::Client => {
                self.swipe_to_clients(|g, _, _| g.update(time, dx, dy));
                Swipe::Client
            }
            Swipe::Workspace(total, switched) => return self.workspace_swipe(total + dx, switched),
            Swipe::Idle => Swipe::Idle,
        };

        if let Swipe::Workspace(..) = self.gestures.route {
            self.workspace_swipe(dx, false);
        }
    }

    /// Switches one workspace once the fingers travelled far enough, left for next.
    fn workspace_swipe(&mut self, total: f64, switched: bool) {
        let switched = switched
            || total.abs() >= SWITCH_PX && {
                let active = self.model.active_workspace();

                let target = if total < 0.0 {
                    active + 1
                } else {
                    active.saturating_sub(1)
                };

                if target < wm_core::focus::WORKSPACES {
                    self.execute(Action::Workspace(target));
                }

                true
            };

        self.gestures.route = Swipe::Workspace(total, switched);
    }

    fn swipe_end(&mut self, time: u32, cancelled: bool) {
        let route = std::mem::take(&mut self.gestures.route);

        if let Swipe::Client = route {
            let serial = self.serial;
            self.swipe_to_clients(|g, _, _| g.end(serial, time, i32::from(cancelled)));
        }
    }

    /// Calls `send` with each swipe object of the focused client.
    fn swipe_to_clients(
        &self,
        send: impl Fn(&swipe::ZwpPointerGestureSwipeV1, u32, &wl_surface::WlSurface),
    ) {
        let Some(over) = &self.host.over else {
            return;
        };

        for (_, gesture) in self
            .gestures
            .swipes
            .iter()
            .filter(|(p, _)| focused(self, p))
        {
            send(gesture, self.serial, over);
        }
    }

    fn pinch_event(&mut self, time: u32, event: Input) {
        let Some(over) = self.host.over.clone() else {
            return;
        };

        for (_, g) in self
            .gestures
            .pinches
            .iter()
            .filter(|(p, _)| focused(self, p))
        {
            match event {
                Input::PinchBegin { fingers } => g.begin(self.serial, time, &over, fingers),
                Input::PinchUpdate {
                    dx,
                    dy,
                    scale,
                    rotation,
                } => g.update(time, dx, dy, scale, rotation),
                Input::PinchEnd { cancelled } => g.end(self.serial, time, i32::from(cancelled)),
                _ => {}
            }
        }
    }

    fn hold_event(&mut self, time: u32, event: Input) {
        let Some(over) = self.host.over.clone() else {
            return;
        };

        for (_, g) in self.gestures.holds.iter().filter(|(p, _)| focused(self, p)) {
            match event {
                Input::HoldBegin { fingers } => g.begin(self.serial, time, &over, fingers),
                Input::HoldEnd { cancelled } => g.end(self.serial, time, i32::from(cancelled)),
                _ => {}
            }
        }
    }
}
