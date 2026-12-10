//! `zwp_pointer_gestures_v1`: swipe, pinch and hold from touchpads.

use crate::{handlers::*, render::animation::PreviewEnd};
use stilra_input::Event as Input;
use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch,
    zwp_pointer_gesture_swipe_v1 as swipe, zwp_pointer_gestures_v1 as gestures,
};

use wayland_server::protocol::wl_pointer::WlPointer;
use wm_core::{action::Action, config::SwipeAction};

/// Finger travel in pixels that switches a workspace.
const SWITCH_PX: f64 = 80.0;

const FLICK_PX: f64 = 24.0;
const FLICK_PX_PER_MS: f64 = 0.6;
const FLICK_AGE_US: u64 = 50_000;

#[derive(Default)]
enum Swipe {
    #[default]
    Idle,
    Pending(u32, u64),
    Client,
    Local(SwipeAction, Travel),
}

struct Travel {
    distance: f64,
    velocity: f64,
    at: u64,
}

impl Travel {
    fn update(&mut self, dx: f64, time: u64) {
        let elapsed = time.saturating_sub(self.at);

        if dx != 0.0 {
            self.distance += dx;
            self.velocity = if (1..=FLICK_AGE_US).contains(&elapsed) {
                dx * 1000.0 / elapsed as f64
            } else {
                0.0
            };
            self.at = time;
        }
    }

    fn commits(&self, time: u64) -> bool {
        self.distance.abs() >= SWITCH_PX
            || self.distance.abs() >= FLICK_PX
                && time.saturating_sub(self.at) <= FLICK_AGE_US
                && self.velocity * self.distance.signum() >= FLICK_PX_PER_MS
    }
}

#[derive(Default)]
pub(crate) struct Gestures {
    swipes: Vec<(WlPointer, swipe::ZwpPointerGestureSwipeV1)>,
    pinches: Vec<(WlPointer, pinch::ZwpPointerGesturePinchV1)>,
    holds: Vec<(WlPointer, hold::ZwpPointerGestureHoldV1)>,
    route: Swipe,
    device: Option<usize>,
    actions: [[SwipeAction; 2]; 2],
}

impl Gestures {
    pub fn configure(&mut self, workspace: bool, actions: [[Option<SwipeAction>; 2]; 2]) {
        let fallback = if workspace {
            SwipeAction::Workspace
        } else {
            SwipeAction::Client
        };
        self.actions = actions.map(|pair| pair.map(|action| action.unwrap_or(fallback)));
    }
}

global!(gestures::ZwpPointerGesturesV1);
requests!(
    gestures::ZwpPointerGesturesV1,
    (),
    |state, _o, req, _ud, init| {
        let gestures = &mut state.seat.handlers.gestures;

        match req {
            gestures::Request::GetSwipeGesture { id, pointer } => {
                gestures.swipes.push((pointer, init.init(id, ())));
            }
            gestures::Request::GetPinchGesture { id, pointer } => {
                gestures.pinches.push((pointer, init.init(id, ())));
            }
            gestures::Request::GetHoldGesture { id, pointer } => {
                gestures.holds.push((pointer, init.init(id, ())));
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
            .hover
            .over
            .as_ref()
            .is_some_and(|over| pointer.id().same_client_as(&over.id()))
}

impl State {
    pub(crate) fn gesture_event(&mut self, device: usize, time: u32, raw_time: u64, event: Input) {
        self.serial = self.serial.wrapping_add(1);
        let gestures = &mut self.seat.handlers.gestures;
        gestures.swipes.retain(|(_, g)| g.is_alive());
        gestures.pinches.retain(|(_, g)| g.is_alive());
        gestures.holds.retain(|(_, g)| g.is_alive());

        match event {
            Input::SwipeBegin { fingers } => {
                self.swipe_end(time, raw_time, true);
                self.seat.handlers.gestures.device = Some(device);
                self.seat.handlers.gestures.route = Swipe::Pending(fingers, raw_time);
            }
            Input::SwipeUpdate { dx, dy } if self.seat.handlers.gestures.device == Some(device) => {
                self.swipe_update(time, raw_time, dx, dy);
            }
            Input::SwipeEnd { cancelled } if self.seat.handlers.gestures.device == Some(device) => {
                self.swipe_end(time, raw_time, cancelled);
            }
            Input::PinchBegin { .. } | Input::PinchUpdate { .. } | Input::PinchEnd { .. } => {
                self.pinch_event(time, event);
            }
            Input::HoldBegin { .. } | Input::HoldEnd { .. } => self.hold_event(time, event),
            _ => {}
        }
    }

    pub(crate) fn cancel_device_swipe(&mut self, device: usize, time: u32) {
        if self.seat.handlers.gestures.device == Some(device) {
            self.swipe_end(time, 0, true);
        }
    }

    pub(crate) fn cancel_workspace_swipe(&mut self) {
        if matches!(self.seat.handlers.gestures.route, Swipe::Local(..)) {
            self.seat.handlers.gestures.route = Swipe::Idle;
            self.seat.handlers.gestures.device = None;
            self.end_workspace_preview(PreviewEnd::Restore);
        }
    }

    fn swipe_update(&mut self, time: u32, raw_time: u64, dx: f64, dy: f64) {
        let route = std::mem::take(&mut self.seat.handlers.gestures.route);

        let route = match route {
            Swipe::Pending(fingers, start) => {
                let action = self.swipe_action(fingers, dx, dy);

                if action == SwipeAction::Client {
                    self.swipe_to_clients(|g, serial, surface| {
                        g.begin(serial, time, surface, fingers)
                    });
                    Swipe::Client
                } else {
                    Swipe::Local(
                        action,
                        Travel {
                            distance: 0.0,
                            velocity: 0.0,
                            at: start,
                        },
                    )
                }
            }
            route => route,
        };

        self.seat.handlers.gestures.route = match route {
            Swipe::Client => {
                self.swipe_to_clients(|g, _, _| g.update(time, dx, dy));
                Swipe::Client
            }
            Swipe::Local(action, mut travel) => {
                travel.update(dx, raw_time);

                if action == SwipeAction::Workspace {
                    if let Some(target) = self.swipe_target(travel.distance) {
                        self.preview_workspace(target, travel.distance);
                    } else {
                        self.end_workspace_preview(PreviewEnd::Restore);
                    }
                }

                Swipe::Local(action, travel)
            }
            route => route,
        };
    }

    fn swipe_action(&self, fingers: u32, dx: f64, dy: f64) -> SwipeAction {
        if self.session_lock.locked() || dx.abs() <= dy.abs() {
            return SwipeAction::Client;
        }

        self.seat
            .handlers
            .gestures
            .actions
            .get(fingers.wrapping_sub(3) as usize)
            .map_or(SwipeAction::Client, |pair| pair[usize::from(dx > 0.0)])
    }

    fn swipe_target(&self, delta: f64) -> Option<usize> {
        let active = self.model.active_workspace();

        if delta < 0.0 {
            (active + 1 < wm_core::focus::WORKSPACES).then_some(active + 1)
        } else if delta > 0.0 {
            active.checked_sub(1)
        } else {
            None
        }
    }

    fn swipe_end(&mut self, time: u32, raw_time: u64, cancelled: bool) {
        self.seat.handlers.gestures.device = None;
        let route = std::mem::take(&mut self.seat.handlers.gestures.route);

        match route {
            Swipe::Client => {
                let serial = self.serial;
                self.swipe_to_clients(|g, _, _| g.end(serial, time, i32::from(cancelled)));
            }
            Swipe::Local(action, travel) => {
                let commit = !cancelled && travel.commits(raw_time);

                let action = match action {
                    SwipeAction::Workspace if commit => {
                        self.swipe_target(travel.distance).map(Action::Workspace)
                    }
                    SwipeAction::Run(action) if commit => Some(action),
                    _ => None,
                };

                self.end_workspace_preview(if action.is_some() {
                    PreviewEnd::Commit
                } else {
                    PreviewEnd::AnimateBack
                });

                if let Some(action) = action {
                    self.focus_by_pointer();
                    self.execute(action);
                    self.focus_by_other();
                }
            }
            _ => {}
        }
    }

    /// Calls `send` with each swipe object of the focused client.
    fn swipe_to_clients(
        &self,
        send: impl Fn(&swipe::ZwpPointerGestureSwipeV1, u32, &wl_surface::WlSurface),
    ) {
        let Some(over) = &self.hover.over else {
            return;
        };

        for (_, gesture) in self
            .seat
            .handlers
            .gestures
            .swipes
            .iter()
            .filter(|(p, _)| focused(self, p))
        {
            send(gesture, self.serial, over);
        }
    }

    fn pinch_event(&mut self, time: u32, event: Input) {
        let Some(over) = self.hover.over.clone() else {
            return;
        };

        for (_, g) in self
            .seat
            .handlers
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
        let Some(over) = self.hover.over.clone() else {
            return;
        };

        for (_, g) in self
            .seat
            .handlers
            .gestures
            .holds
            .iter()
            .filter(|(p, _)| focused(self, p))
        {
            match event {
                Input::HoldBegin { fingers } => g.begin(self.serial, time, &over, fingers),
                Input::HoldEnd { cancelled } => g.end(self.serial, time, i32::from(cancelled)),
                _ => {}
            }
        }
    }
}
