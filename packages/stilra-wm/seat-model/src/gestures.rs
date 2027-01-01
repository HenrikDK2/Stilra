//! What the compositor keeps for `zwp_pointer_gestures_v1`: bound objects and the running swipe.

use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch,
    zwp_pointer_gesture_swipe_v1 as swipe,
};
use wayland_server::{
    Resource,
    backend::ObjectId,
    protocol::{wl_pointer::WlPointer, wl_surface::WlSurface},
};
use wm_settings::config::SwipeAction;

/// Finger travel in pixels that switches a workspace.
const SWITCH_PX: f64 = 80.0;

const FLICK_PX: f64 = 24.0;
const FLICK_PX_PER_MS: f64 = 0.6;
const FLICK_AGE_US: u64 = 50_000;

#[derive(Default)]
pub enum Swipe {
    #[default]
    Idle,
    Pending(u32, u64),
    Client,
    Local(SwipeAction, Travel),
}

pub struct Travel {
    pub distance: f64,
    pub velocity: f64,
    pub at: u64,
}

impl Travel {
    pub fn update(&mut self, dx: f64, time: u64) {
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

    pub fn commits(&self, time: u64) -> bool {
        self.distance.abs() >= SWITCH_PX
            || self.distance.abs() >= FLICK_PX
                && time.saturating_sub(self.at) <= FLICK_AGE_US
                && self.velocity * self.distance.signum() >= FLICK_PX_PER_MS
    }
}

#[derive(Default)]
pub struct Gestures {
    pub swipes: Vec<(WlPointer, swipe::ZwpPointerGestureSwipeV1)>,
    pub pinches: Vec<(WlPointer, pinch::ZwpPointerGesturePinchV1)>,
    pub holds: Vec<(WlPointer, hold::ZwpPointerGestureHoldV1)>,
    pub route: Swipe,
    pub device: Option<usize>,
    /// Where the running gesture of a client began. Its events keep going there, whatever
    /// comes under the pointer meanwhile.
    pub target: Option<WlSurface>,
    pub actions: [[SwipeAction; 2]; 2],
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

    pub fn prune_dead(&mut self) {
        self.swipes.retain(|(p, g)| p.is_alive() && g.is_alive());
        self.pinches.retain(|(p, g)| p.is_alive() && g.is_alive());
        self.holds.retain(|(p, g)| p.is_alive() && g.is_alive());
    }

    pub fn client_count(&self, id: &ObjectId) -> usize {
        self.swipes
            .iter()
            .filter(|(_, g)| g.id().same_client_as(id))
            .count()
            + self
                .pinches
                .iter()
                .filter(|(_, g)| g.id().same_client_as(id))
                .count()
            + self
                .holds
                .iter()
                .filter(|(_, g)| g.id().same_client_as(id))
                .count()
    }
}
