//! `xdg_toplevel_tag_manager_v1`: a stable per-window tag for window rules.
//!
//! `app tag:<name> { }` blocks match toplevels whose tag matches `<name>`
//! (same `*` rules as app ids), for placement, floating, effects and borders.
//! The description is only a label for people and is not kept.
use super::toplevel::Toplevel;
use crate::handlers::*;
use crate::render::effects::EffectsState as _;
use crate::user_data::Data;
use crate::window_management::window::WindowSurface as _;
use wayland_protocols::xdg::toplevel_tag::v1::server::xdg_toplevel_tag_manager_v1 as manager;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::XdgToplevelTagManagerV1, _>(1, Data(()));
}

global!(manager::XdgToplevelTagManagerV1);

requests!(
    manager::XdgToplevelTagManagerV1,
    Data<()>,
    |state, _object, req, _data, _init| {
        let manager::Request::SetToplevelTag { toplevel, tag } = req else {
            return;
        };

        let Some(role) = toplevel.data::<Toplevel>() else {
            return;
        };

        let Some(index) = state.surfaces.iter().position(|s| s.obj == role.surface) else {
            return;
        };

        let surface = &mut state.surfaces[index];
        surface.window.tag = Some(wm_core::text::clamp(&tag).to_owned());
        surface.material.settings = state
            .style
            .effects
            .resolve(&state.style.apps, surface.window());
        surface.set_outline(state.style.outline);

        if surface.mapped {
            state.panel.dirty = true;
            state.resolve_effects();
        }
    }
);
