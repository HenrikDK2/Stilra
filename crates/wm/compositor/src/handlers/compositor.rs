use super::*;
use wm_core::layout::Rect;
global!(wl_compositor::WlCompositor);
requests!(
    wl_compositor::WlCompositor,
    (),
    |s, _obj, req, _ud, init| {
        match req {
            wl_compositor::Request::CreateSurface { id } => {
                let obj = init.init(id, ());
                s.new_surface(obj);
            }
            wl_compositor::Request::CreateRegion { id } => {
                init.init(id, ());
            }
            _ => {}
        }
    }
);
requests!(wl_region::WlRegion);
requests!(wl_callback::WlCallback);
requests!(wl_surface::WlSurface, (), |s, obj, req, _ud, init| {
    use wl_surface::Request::*;
    let Some(surf) = s.surface_mut(obj) else {
        return;
    };
    match req {
        Attach { buffer, .. } => surf.pending = Some(buffer),
        Damage {
            x,
            y,
            width,
            height,
        }
        | DamageBuffer {
            x,
            y,
            width,
            height,
        } => surf.damage.add(Rect::new(x, y, width, height)),
        Frame { callback } => surf.callbacks.push(init.init(callback, ())),
        Commit => s.commit(obj),
        _ => {}
    }
});
