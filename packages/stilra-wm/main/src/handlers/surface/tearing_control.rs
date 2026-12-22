use crate::handlers::*;
use wayland_protocols::wp::tearing_control::v1::server::{
    wp_tearing_control_manager_v1 as manager, wp_tearing_control_v1 as control,
};

/// Surface-owned hint state follows the same commit boundaries as its buffer.
#[derive(Default)]
pub struct Hints {
    active: bool,
    pub pending: Option<bool>,
    pub cached: Option<bool>,
    pub current: bool,
}

impl Hints {
    /// The client has a tearing-control object and so decides by itself.
    pub fn requested(&self) -> bool {
        self.active
    }

    pub fn commit_slot(&mut self, subsurface: bool) -> &mut Option<bool> {
        if subsurface {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpTearingControlManagerV1, _>(1, ());
}

global!(manager::WpTearingControlManagerV1);

surface_extension!(
    manager::WpTearingControlManagerV1,
    GetTearingControl,
    |surface| !std::mem::replace(&mut surface.hints.tearing.active, true),
    manager::Error::TearingControlExists,
    "duplicate tearing control",
);

requests!(
    control::WpTearingControlV1,
    wl_surface::WlSurface,
    |state, _object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            return;
        };

        match req {
            control::Request::SetPresentationHint {
                hint: WEnum::Value(hint),
            } => {
                surface.hints.tearing.pending = Some(hint == control::PresentationHint::Async);
            }
            control::Request::Destroy => {
                surface.hints.tearing.active = false;
                surface.hints.tearing.pending = Some(false);
            }
            _ => {}
        }
    }
);
