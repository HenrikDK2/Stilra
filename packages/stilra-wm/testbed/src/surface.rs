//! Surfaces as a new `wl_surface` of a Wayland client leaves them in the compositor.

use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::{
    self, ZwlrLayerSurfaceV1,
};
use wayland_server::protocol::wl_callback::{self, WlCallback};
use wayland_server::protocol::wl_surface::{self, WlSurface};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle};
use wm_core_api::damage::Damage;
use wm_output::scale::Scale;
use wm_state::{State, Surface};

/// The testbed's user data of a `wl_surface`; its requests do nothing.
pub struct SurfaceData;

impl Dispatch<WlSurface, SurfaceData> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlSurface,
        _: wl_surface::Request,
        _: &SurfaceData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

/// Largest buffer side a surface tracks damage for, as in the compositor.
const DAMAGE_SIDE: i32 = 8192;

/// Appends a role-less, unmapped surface for `obj`.
pub(crate) fn push(state: &mut State, obj: WlSurface) {
    let id = state.next_id;
    state.next_id = state.next_id.wrapping_add(1).max(1);
    state.scratch.children.reserve(state.surfaces.len() + 1);
    state.surfaces.push(Surface {
        trace: Default::default(),
        dma: Default::default(),
        held: None,
        hints: Default::default(),
        scaling: Default::default(),
        sync: None,
        x: Default::default(),
        xwayland: Default::default(),
        material: wm_state::Material {
            settings: state.style.effects,
            ..Default::default()
        },
        regions: Default::default(),
        popups: Default::default(),
        sub: None,
        obj,
        id,
        xdg: None,
        window: Default::default(),
        layer_shell: Default::default(),
        lock: None,
        drag: Default::default(),
        scale: Scale::ONE,
        entered: 0,
        last_output: None,
        output: None,
        order: Default::default(),
        mapped: false,
        map_generation: 0,
        commit_generation: 0,
        rect: None,
        visual: None,
        active: false,
        decoration: wm_state::Decoration {
            border: false,
            tiled_outline: false,
            corners: Default::default(),
            corner_key: None,
            outline: state.style.outline,
            border_color: state.style.outline.inactive,
            indicator: wm_state::FocusIndicator {
                marked: false,
                handle: state.render.anim.indicator.machine.config.style
                    == wm_settings::config::IndicatorStyle::Handle,
                handle_color: [0; 4],
            },
            scale: Scale::ONE,
        },
        staged: Default::default(),
        frames: Default::default(),
        damage: Damage::new(DAMAGE_SIDE, DAMAGE_SIDE),
        image: Default::default(),
        content: Default::default(),
        captured: false,
        configures: Default::default(),
        size: Default::default(),
    });
}

impl Dispatch<ZwlrLayerSurfaceV1, SurfaceData> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrLayerSurfaceV1,
        _: zwlr_layer_surface_v1::Request,
        _: &SurfaceData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<WlCallback, SurfaceData> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlCallback,
        _: wl_callback::Request,
        _: &SurfaceData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
