use super::*;
global!(zwlr_layer_shell_v1::ZwlrLayerShellV1);
requests!(
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    (),
    |s, _obj, req, _ud, init| {
        if let zwlr_layer_shell_v1::Request::GetLayerSurface { id, surface, .. } = req {
            let role = init.init(id, surface.clone());
            if let Some(surf) = s.prepare(&surface) {
                surf.layer = Some(role)
            } else {
                role.post_error(0u32, "missing surface")
            }
        }
    }
);
requests!(
    zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    wl_surface::WlSurface,
    |s, _obj, req, surface, _init| {
        use zwlr_layer_surface_v1::Request::*;
        let Some(surf) = s.surface_mut(surface) else {
            return;
        };
        match req {
            SetSize { width, height } => {
                surf.requested = (
                    width.min(i32::MAX as u32) as i32,
                    height.min(i32::MAX as u32) as i32,
                )
            }
            SetAnchor {
                anchor: WEnum::Value(anchor),
            } => surf.anchor = anchor.bits(),
            SetKeyboardInteractivity {
                keyboard_interactivity: WEnum::Value(mode),
            } => surf.interactive = mode != zwlr_layer_surface_v1::KeyboardInteractivity::None,
            _ => {}
        }
    }
);
