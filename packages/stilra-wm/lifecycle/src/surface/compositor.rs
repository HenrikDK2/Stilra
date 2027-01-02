use crate::Data;
use crate::hooks::WindowManager;
use wm_buffer::staged::Update;
use wm_commit_apply::subsurfaces::SubsurfacesStateOps as _;
use wm_proto_base::handlers::seat::input_method::SeatInputMethodState as _;
use wm_state::InputRegionUpdate;
use wm_window_ops::lifecycle::LifecycleState as _;

use wayland_server::protocol::{wl_callback, wl_compositor, wl_surface};
use wayland_server::{Resource, WEnum};
use wm_core_api::layout::Rect;
use wm_state::State;
use wm_surface_proto::region;
global!(wl_compositor::WlCompositor);

/// Most live surfaces one client may hold; more is a protocol error.
pub const MAX_CLIENT_SURFACES: usize = 4096;

/// Frame callbacks one client may have waiting; they are answered at most once per frame.
pub const MAX_PENDING_CALLBACKS: usize = 4096;

/// Callbacks on one surface below which the client's total is not worth counting.
const CALLBACKS_UNCOUNTED: usize = 64;

/// Whether the client of `obj`, whose own surface holds `own` pending frame callbacks,
/// already has the most pending frame callbacks.
fn too_many_callbacks(state: &State, obj: &wl_surface::WlSurface, own: usize) -> bool {
    if own < CALLBACKS_UNCOUNTED {
        return false;
    }

    let client = obj.client().map(|client| client.id());
    let total: usize = state
        .surfaces
        .iter()
        .filter(|surface| surface.obj.client().map(|client| client.id()) == client)
        .map(|surface| surface.frames.callbacks.len())
        .sum();

    total >= MAX_PENDING_CALLBACKS
}

/// Live surfaces owned by the client of `obj`, `obj` included once tracked.
pub fn client_surface_count(state: &State, obj: &wl_surface::WlSurface) -> usize {
    let client = obj.client().map(|client| client.id());

    state
        .surfaces
        .iter()
        .filter(|surface| surface.obj.client().map(|client| client.id()) == client)
        .count()
}
requests!(
    wl_compositor::WlCompositor,
    Data<()>,
    |s, compositor, req, _ud, init| {
        match req {
            wl_compositor::Request::CreateSurface { id } => {
                let obj = init.init(id, Data(()));

                if client_surface_count(s, &obj) >= MAX_CLIENT_SURFACES {
                    compositor.post_error(0u32, "too many surfaces");
                    return;
                }

                s.new_surface(obj);
            }
            wl_compositor::Request::CreateRegion { id } => region::create(init, id),
            _ => {}
        }
    }
);
requests!(wl_callback::WlCallback);
tracked_requests!(wl_surface::WlSurface, Data<()>, |s, obj, req, _ud, init| {
    use wl_surface::Request::*;

    if let Frame { callback } = req {
        let callback = init.init(callback, Data(()));

        // One lookup serves the limit check and the push; an untracked surface gets neither.
        if let Some(index) = s.surfaces.iter().position(|surface| surface.obj == *obj) {
            if too_many_callbacks(s, obj, s.surfaces[index].frames.callbacks.len()) {
                obj.post_error(
                    wl_surface::Error::InvalidSize,
                    "too many pending frame callbacks",
                );
            } else {
                s.surfaces[index].frames.callbacks.push(callback);
                s.note_callback_request();
            }
        }

        return;
    }

    let bounds = s.bounds();
    let Some(surf) = s.surface_mut(obj) else {
        return;
    };

    match req {
        SetInputRegion { region } => {
            surf.regions.pending_input = region
                .and_then(|r| region::of(&r))
                .map_or(InputRegionUpdate::Clear, InputRegionUpdate::Set);
        }
        SetOpaqueRegion { region } => {
            let mut region = region.and_then(|r| region::of(&r)).unwrap_or_default();
            region.cache_coverage(bounds);
            surf.regions.pending_opaque = Some(region);
        }
        Attach { buffer, x, y } => {
            surf.staged.buffer = buffer.map_or(Update::Clear, Update::Set);

            if obj.version() < 5 {
                surf.drag.pending_offset = Some((x, y));
            }
        }
        Offset { x, y } => surf.drag.pending_offset = Some((x, y)),
        Damage {
            x,
            y,
            width,
            height,
        } => {
            if width <= 0 || height <= 0 {
                return;
            }

            let damage = Rect::new(x, y, width, height);

            if surf.scaling.pending.defers_damage() {
                let damage = damage.clip(Rect::new(0, 0, i32::MAX, i32::MAX));
                surf.scaling.viewport_damage = Some(
                    surf.scaling
                        .viewport_damage
                        .map_or(damage, |prior| prior.union(damage)),
                );
                return;
            }

            let damage = surf.scaling.pending.surface_damage_to_buffer(damage);
            surf.damage.add(damage);
        }
        DamageBuffer {
            x,
            y,
            width,
            height,
        } => surf.damage.add(Rect::new(x, y, width, height)),
        SetBufferScale { scale } => {
            if scale < 1 {
                obj.post_error(
                    wl_surface::Error::InvalidScale,
                    "buffer scale must be positive",
                );
                return;
            }

            surf.scaling.pending.buffer_scale = scale;
        }
        SetBufferTransform { transform } => match transform {
            WEnum::Value(transform) => {
                surf.scaling.pending.transform =
                    wm_output::scale::surface::Transform(transform as u32);
            }
            WEnum::Unknown(_) => {
                obj.post_error(
                    wl_surface::Error::InvalidTransform,
                    "unknown buffer transform",
                );
            }
        },
        Frame { .. } => {}
        Commit => s.commit::<WindowManager>(obj),
        Destroy => s.ime_surface_destroying(obj),
        _ => {}
    }
});
