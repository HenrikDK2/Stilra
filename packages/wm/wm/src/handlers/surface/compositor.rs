use crate::{handlers::staged::Update, state::InputRegionUpdate};

use crate::handlers::*;
use wm_core::layout::Rect;
global!(wl_compositor::WlCompositor);

/// Most live surfaces one client may hold; more is a protocol error.
pub(crate) const MAX_CLIENT_SURFACES: usize = 4096;

impl State {
    /// Live surfaces owned by the client of `obj`, `obj` included once tracked.
    pub(crate) fn client_surface_count(&self, obj: &wl_surface::WlSurface) -> usize {
        let client = obj.client().map(|client| client.id());

        self.surfaces
            .iter()
            .filter(|surface| surface.obj.client().map(|client| client.id()) == client)
            .count()
    }
}
requests!(
    wl_compositor::WlCompositor,
    (),
    |s, compositor, req, _ud, init| {
        match req {
            wl_compositor::Request::CreateSurface { id } => {
                let obj = init.init(id, ());

                if s.client_surface_count(&obj) >= MAX_CLIENT_SURFACES {
                    compositor.post_error(0u32, "too many surfaces");
                    return;
                }

                s.new_surface(obj);
            }
            wl_compositor::Request::CreateRegion { id } => {
                init.init(id, std::sync::Mutex::new(crate::effects::Region::default()));
            }
            _ => {}
        }
    }
);
pub(super) type RegionData = std::sync::Mutex<crate::effects::Region>;
requests!(
    wl_region::WlRegion,
    RegionData,
    |_s, _obj, req, data, _init| {
        match req {
            wl_region::Request::Add {
                x,
                y,
                width,
                height,
            } => data.lock().unwrap().add(Rect::new(x, y, width, height)),
            wl_region::Request::Subtract {
                x,
                y,
                width,
                height,
            } => data
                .lock()
                .unwrap()
                .subtract(Rect::new(x, y, width, height)),
            _ => {}
        }
    }
);
requests!(wl_callback::WlCallback);
tracked_requests!(wl_surface::WlSurface, (), |s, obj, req, _ud, init| {
    use wl_surface::Request::*;
    let bounds = s.bounds();
    let Some(surf) = s.surface_mut(obj) else {
        return;
    };

    match req {
        SetInputRegion { region } => {
            surf.pending_input_region = region
                .and_then(|r| r.data::<RegionData>().map(|v| v.lock().unwrap().clone()))
                .map_or(InputRegionUpdate::Clear, InputRegionUpdate::Set);
        }
        SetOpaqueRegion { region } => {
            let mut region = region
                .and_then(|r| r.data::<RegionData>().map(|v| v.lock().unwrap().clone()))
                .unwrap_or_default();
            region.cache_coverage(bounds);
            surf.pending_opaque = Some(region);
        }
        Attach { buffer, x, y } => {
            surf.pending = buffer.map_or(Update::Clear, Update::Set);

            if obj.version() < 5 {
                surf.pending_drag_offset = Some((x, y));
            }
        }
        Offset { x, y } => surf.pending_drag_offset = Some((x, y)),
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
                surf.scaling.pending.transform = crate::scale::surface::Transform(transform as u32);
            }
            WEnum::Unknown(_) => {
                obj.post_error(
                    wl_surface::Error::InvalidTransform,
                    "unknown buffer transform",
                );
            }
        },
        Frame { callback } => surf.callbacks.push(init.init(callback, ())),
        Commit => s.commit(obj),
        Destroy => s.ime_surface_destroying(obj),
        _ => {}
    }
});
