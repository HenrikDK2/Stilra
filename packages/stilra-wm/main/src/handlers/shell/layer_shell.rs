use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::role::RoleState as _;
use crate::handlers::*;
use crate::state::access::AccessState as _;
use crate::user_data::Data;
use crate::window_management::window::WindowSurface as _;
use wm_surface_model::layer_layout::stack;
restricted!(zwlr_layer_shell_v1::ZwlrLayerShellV1);
requests!(
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    Data<()>,
    |s, obj, req, _ud, init| {
        if let zwlr_layer_shell_v1::Request::GetLayerSurface {
            id,
            surface,
            layer,
            namespace,
            output,
        } = req
        {
            let WEnum::Value(layer) = layer else {
                obj.post_error(zwlr_layer_shell_v1::Error::InvalidLayer, "unknown layer");
                return;
            };

            if s.surface_mut(&surface).is_some_and(|surface| {
                surface.has_role() || surface.xdg.as_ref().is_some_and(Resource::is_alive)
            }) {
                obj.post_error(
                    zwlr_layer_shell_v1::Error::Role,
                    "surface already has a role",
                );
                return;
            }

            let role = init.init(id, Data(surface.clone()));
            // A null output means the focused one.
            let output_id = output
                .as_ref()
                .map(crate::output::outputs::output_id)
                .unwrap_or_else(|| {
                    s.outputs
                        .get(s.model.focused_monitor())
                        .or_else(|| s.outputs.first())
                        .map_or(0, |o| o.id)
                });

            if let Some(surf) = s.prepare(&surface) {
                surf.layer_shell.initial_stack = stack(layer);
                surf.layer_shell.pending_layout = Default::default();
                surf.layer_shell.pending_layout.stack = stack(layer);
                surf.layer_shell.layout = surf.layer_shell.pending_layout;
                surf.order.layer = stack(layer);
                surf.layer_shell.role = Some(role);
                surf.layer_shell.namespace = namespace;
                surf.layer_shell.output = output_id
            } else {
                role.post_error(0u32, "missing surface")
            }
        }
    }
);
tracked_requests!(
    zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    Data<wl_surface::WlSurface>,
    |s, _obj, req, surface, _init| {
        use zwlr_layer_surface_v1::Request::GetPopup;

        if let GetPopup { popup } = req {
            adopt_popup(s, _obj, surface, &popup);
        } else if let Some(surf) = s.surface_mut(surface) {
            update_pending(&mut surf.layer_shell.pending_layout, req);
        }
    }
);

fn update_pending(
    layout: &mut crate::window_management::layers::LayerLayout,
    req: zwlr_layer_surface_v1::Request,
) {
    use zwlr_layer_surface_v1::Request::*;

    match req {
        SetLayer {
            layer: WEnum::Value(layer),
        } => {
            layout.stack = stack(layer);
        }
        SetMargin {
            top,
            right,
            bottom,
            left,
        } => {
            layout.margin = [top, right, bottom, left];
        }
        SetExclusiveZone { zone } => layout.zone = zone,
        SetSize { width, height } => {
            layout.size = (
                width.min(i32::MAX as u32) as i32,
                height.min(i32::MAX as u32) as i32,
            )
        }
        SetAnchor {
            anchor: WEnum::Value(anchor),
        } => layout.anchor = anchor,
        SetKeyboardInteractivity {
            keyboard_interactivity: WEnum::Value(mode),
        } => layout.keyboard = mode,
        _ => {}
    }
}

fn adopt_popup(
    state: &mut State,
    layer_obj: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    parent: &wl_surface::WlSurface,
    popup: &xdg_popup::XdgPopup,
) {
    let Some(parent_stack) = state.surface_mut(parent).map(|surf| surf.order.layer) else {
        return;
    };

    let Data((child, placement)) = popup
        .data::<Data<(wl_surface::WlSurface, super::positioner::Positioner)>>()
        .unwrap();
    if child == parent
        || state.surface_mut(child).is_some_and(|w| {
            w.has_assigned_role()
                || w.popups
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.is_alive() && pending != popup)
                || w.mapped
        })
    {
        layer_obj.post_error(
            zwlr_layer_surface_v1::Error::InvalidSurfaceState,
            "popup already parented or has a role",
        );
        return;
    }

    if let Some(w) = state.prepare(child) {
        w.popups.pending = None;
        w.order.layer = parent_stack;
        w.popups.xdg = Some(Popup {
            role: popup.clone(),
            parent: parent.clone(),
            placement: *placement,
            grabbed: false,
            dismissed: false,
            pending_configure: false,
        });
    }
}
