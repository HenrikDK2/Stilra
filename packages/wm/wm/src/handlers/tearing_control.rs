use super::*;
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

requests!(
    manager::WpTearingControlManagerV1,
    (),
    |state, manager, req, _data, init| {
        if let manager::Request::GetTearingControl { id, surface } = req {
            init.init(id, surface.clone());

            if let Some(surface) = state.surface_mut(&surface) {
                if surface.tearing.active {
                    manager.post_error(
                        manager::Error::TearingControlExists,
                        "duplicate tearing control",
                    );
                } else {
                    surface.tearing.active = true;
                }
            }
        }
    }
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
                surface.tearing.pending = Some(hint == control::PresentationHint::Async);
            }
            control::Request::Destroy => {
                surface.tearing.active = false;
                surface.tearing.pending = Some(false);
            }
            _ => {}
        }
    }
);
