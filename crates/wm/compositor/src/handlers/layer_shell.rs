use super::*;
fn stack(layer: zwlr_layer_shell_v1::Layer) -> i8 {
    use zwlr_layer_shell_v1::Layer::*;
    match layer {
        Background => -2,
        Bottom => -1,
        Overlay => 2,
        _ => 1,
    }
}
global!(zwlr_layer_shell_v1::ZwlrLayerShellV1);
requests!(
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    (),
    |s, _obj, req, _ud, init| {
        if let zwlr_layer_shell_v1::Request::GetLayerSurface {
            id,
            surface,
            layer: WEnum::Value(layer),
            ..
        } = req
        {
            let role = init.init(id, surface.clone());
            if let Some(surf) = s.prepare(&surface) {
                surf.stack = stack(layer);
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
            GetPopup { popup } => {
                let stack = surf.stack;
                let (child, placement) = popup
                    .data::<(wl_surface::WlSurface, super::shell::Positioner)>()
                    .unwrap();
                if s.surface_mut(child)
                    .is_some_and(|w| w.popup.is_some() || w.mapped)
                {
                    _obj.post_error(
                        zwlr_layer_surface_v1::Error::InvalidSurfaceState,
                        "popup already parented",
                    );
                    return;
                }
                if let Some(w) = s.prepare(child) {
                    w.stack = stack;
                    w.popup = Some(Popup {
                        role: popup.clone(),
                        parent: surface.clone(),
                        placement: *placement,
                        grabbed: false,
                        dismissed: false,
                    });
                }
            }
            SetLayer {
                layer: WEnum::Value(layer),
            } => {
                surf.stack = stack(layer);
                if let Some(rect) = surf.rect {
                    s.dirty.add(rect);
                }
            }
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
