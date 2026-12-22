//! `zwp_pointer_gestures_v1`: swipe, pinch and hold from touchpads.

mod protocol;
pub use protocol::register;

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
    pub(super) swipes: Vec<(WlPointer, swipe::ZwpPointerGestureSwipeV1)>,
    pub(super) pinches: Vec<(WlPointer, pinch::ZwpPointerGesturePinchV1)>,
    pub(super) holds: Vec<(WlPointer, hold::ZwpPointerGestureHoldV1)>,
    route: Swipe,
    device: Option<usize>,
    /// Where the running gesture of a client began. Its events keep going there, whatever
    /// comes under the pointer meanwhile.
    target: Option<wl_surface::WlSurface>,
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

/// Where one event of a client's gesture stands in it.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Begin,
    Update,
    End,
}

/// Whether `pointer` belongs to the client of `surface`.
fn owns(pointer: &WlPointer, surface: &wl_surface::WlSurface) -> bool {
    pointer.is_alive() && pointer.id().same_client_as(&surface.id())
}

impl State {
    pub(crate) fn gesture_event(&mut self, device: usize, time: u32, raw_time: u64, event: Input) {
        self.serial = self.serial.wrapping_add(1);
        self.seat.handlers.gestures.prune_dead();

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
                    self.swipe_to_clients(Step::Begin, |g, serial, surface| {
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
                self.swipe_to_clients(Step::Update, |g, _, _| g.update(time, dx, dy));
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
        if self.session.lock.locked() || dx.abs() <= dy.abs() {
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
                self.swipe_to_clients(Step::End, |g, _, _| {
                    g.end(serial, time, i32::from(cancelled));
                });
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

    /// The surface an event of a client's gesture belongs to: the one under the pointer when
    /// the gesture began. A gesture that a lock screen covers stays unfinished, as unseen.
    fn gesture_surface(&mut self, step: Step) -> Option<wl_surface::WlSurface> {
        let over = &self.pointer.hover.over;
        let locked = self.session.lock.locked();
        let target = &mut self.seat.handlers.gestures.target;

        if step == Step::Begin {
            target.clone_from(over);
        } else if locked && target != over {
            *target = None;
        }

        if step == Step::End {
            target.take()
        } else {
            target.clone()
        }
    }

    /// Calls `send` with each swipe object of the client the gesture began on.
    fn swipe_to_clients(
        &mut self,
        step: Step,
        send: impl Fn(&swipe::ZwpPointerGestureSwipeV1, u32, &wl_surface::WlSurface),
    ) {
        let Some(surface) = self.gesture_surface(step) else {
            return;
        };

        for (_, gesture) in self
            .seat
            .handlers
            .gestures
            .swipes
            .iter()
            .filter(|(pointer, _)| owns(pointer, &surface))
        {
            send(gesture, self.serial, &surface);
        }
    }

    fn pinch_event(&mut self, time: u32, event: Input) {
        let step = match event {
            Input::PinchBegin { .. } => Step::Begin,
            Input::PinchEnd { .. } => Step::End,
            _ => Step::Update,
        };
        let Some(surface) = self.gesture_surface(step) else {
            return;
        };

        for (_, g) in self
            .seat
            .handlers
            .gestures
            .pinches
            .iter()
            .filter(|(pointer, _)| owns(pointer, &surface))
        {
            match event {
                Input::PinchBegin { fingers } => g.begin(self.serial, time, &surface, fingers),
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
        let step = if matches!(event, Input::HoldBegin { .. }) {
            Step::Begin
        } else {
            Step::End
        };
        let Some(surface) = self.gesture_surface(step) else {
            return;
        };

        for (_, g) in self
            .seat
            .handlers
            .gestures
            .holds
            .iter()
            .filter(|(pointer, _)| owns(pointer, &surface))
        {
            match event {
                Input::HoldBegin { fingers } => g.begin(self.serial, time, &surface, fingers),
                Input::HoldEnd { cancelled } => g.end(self.serial, time, i32::from(cancelled)),
                _ => {}
            }
        }
    }
}
