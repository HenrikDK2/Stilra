use super::*;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::panel_capture::PanelCaptureLive as _;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;

/// Layers behaviour of the surface.
pub(crate) trait LayersSurface {
    /// `Some(exclusive)` for a layer surface, `None` for other roles.
    fn layer_exclusive(&self) -> Option<bool>;
    fn exclusive_keyboard(&self) -> bool;
    fn is_notification(&self) -> bool;
    fn is_panel(&self) -> bool;
    fn is_wallpaper(&self) -> bool;
    fn arranged_layer_rect(&self) -> Rect;
}

impl LayersSurface for Surface {
    fn layer_exclusive(&self) -> Option<bool> {
        self.layer_shell
            .role
            .is_some()
            .then(|| self.exclusive_keyboard())
    }

    #[inline]
    fn exclusive_keyboard(&self) -> bool {
        self.layer_shell.layout.keyboard == KeyboardInteractivity::Exclusive
    }

    fn is_notification(&self) -> bool {
        self.layer_shell.role.is_some()
            && self.layer_shell.namespace == wm_core::config::NOTIFICATIONS_LAYER
    }

    #[inline]
    fn is_panel(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "panel"
    }

    #[inline]
    fn is_wallpaper(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "wallpaper"
    }

    fn arranged_layer_rect(&self) -> Rect {
        let layout = self.layer_shell.layout.to_physical(self.scale);
        let mut rect = layout.rect(self.layer_shell.bounds);

        // Look's fixed-size overlay has internal padding above its query.
        // A 56 px layer inset puts the visible query near 72 logical px.
        if self.layer_shell.namespace == "lookapp"
            && layout.stack == 2
            && layout.anchor.is_empty()
            && layout.zone <= 0
            && layout.size.0 > 0
            && layout.size.1 > 0
        {
            let top = self
                .layer_shell
                .bounds
                .y
                .saturating_add(self.scale.to_physical(56));
            rect.y = rect.y.min(top);
        }

        rect
    }
}

pub(crate) use wm_surface_model::layer_layout::LayerLayout;

/// Whether a fullscreen window is current on top-layer surface `s`'s output.
pub(super) fn under_fullscreen(model: &Desktop, outputs: &[Output], surface: &Surface) -> bool {
    surface.layer_shell.role.is_some()
        && surface.order.layer == 1
        && outputs
            .iter()
            .position(|output| output.id == surface.layer_shell.output)
            .and_then(|index| model.current_on(index))
            .is_some_and(|id| model.fullscreen(id))
}

/// Keyboard focus rank of a layer surface: exclusive first, then higher layers.
type FocusRank = (bool, i8);

/// Layers behaviour of the compositor.
pub(crate) trait LayersState {
    /// A mapped exclusive-keyboard screenshot overlay. Other clients cannot take focus
    /// from it: activation requests only mark urgency, and X11 focus requests do the same.
    fn screenshot_overlay_active(&self) -> bool;
    fn focus_clicked_layer(&mut self);
    /// Places layer surfaces on their outputs, reserves their exclusive
    /// zones from each monitor's usable area and returns the layer surface
    /// that takes keyboard focus, if any: of equals the one on the focused monitor.
    fn arrange_layers(&mut self) -> Option<u32>;
    /// Layer surfaces of output `index`: returns its usable area and its
    /// keyboard focus candidate with rank.
    fn arrange_output_layers(&mut self, index: usize) -> (Rect, Option<(u32, FocusRank)>);
}

impl LayersState for State {
    fn screenshot_overlay_active(&self) -> bool {
        self.surfaces.iter().any(|s| {
            s.mapped
                && s.layer_shell.role.is_some()
                && s.layer_shell.namespace == "screenshot"
                && s.exclusive_keyboard()
        })
    }

    fn focus_clicked_layer(&mut self) {
        let target = self
            .pointer
            .hover
            .over
            .as_ref()
            .and_then(|obj| self.surfaces.iter().find(|s| s.obj == *obj));
        let next = target
            .and_then(|surface| match &surface.popups.xdg {
                Some(popup) => self
                    .surfaces
                    .iter()
                    .find(|parent| parent.obj == popup.parent),
                None => Some(surface),
            })
            .filter(|s| {
                s.layer_shell.role.is_some()
                    && s.layer_shell.layout.keyboard == KeyboardInteractivity::OnDemand
            })
            .map(|s| s.id);

        if next != self.demand_focus {
            self.demand_focus = next;
            self.arrange();
        }
    }

    fn arrange_layers(&mut self) -> Option<u32> {
        let focused = self.model.focused_monitor();
        let mut focus = None;
        let mut priority = None;

        for index in 0..self.outputs.len() {
            let (area, candidate) = self.arrange_output_layers(index);

            if let Some((id, rank)) = candidate {
                let rank = (rank, index == focused);
                if priority.is_none_or(|old| rank >= old) {
                    focus = Some(id);
                    priority = Some(rank);
                }
            }

            self.model.set_monitor_area(index, area);
        }

        if self.demand_focus != focus {
            self.demand_focus = None;
        }

        focus
    }

    fn arrange_output_layers(&mut self, index: usize) -> (Rect, Option<(u32, FocusRank)>) {
        let hold_notifications = self.notification_hold();
        let outputs = &self.outputs;
        let bounds = outputs[index].canvas;
        let mut area = bounds;
        let mut focus = None;

        let id = outputs[index].id;
        let on_output = |s: &Surface| s.layer_shell.output == id;

        if !self
            .surfaces
            .iter()
            .any(|s| s.mapped && s.layer_shell.role.is_some())
        {
            return (area, None);
        }

        for stack in [2, 1, -1, -2] {
            for s in self.surfaces.iter_mut().filter(|s| {
                s.mapped && s.layer_shell.role.is_some() && s.order.layer == stack && on_output(s)
            }) {
                let layout = s.layer_shell.layout.to_physical(s.scale);

                if hold_notifications && s.is_notification() {
                    s.layer_shell.bounds = area;
                    continue;
                }

                if let Some(edge) = layout.exclusive_edge() {
                    s.layer_shell.bounds = area;
                    layout.reserve(&mut area, edge);
                }

                let rank = match layout.keyboard {
                    KeyboardInteractivity::Exclusive => (true, stack),
                    KeyboardInteractivity::OnDemand if self.demand_focus == Some(s.id) => {
                        (false, stack)
                    }
                    _ => continue,
                };

                if focus.is_none_or(|(_, old)| rank >= old) {
                    focus = Some((s.id, rank));
                }
            }
        }

        for s in self.surfaces.iter_mut().filter(|s| {
            s.layer_shell.role.is_some()
                && s.layer_shell.layout.exclusive_edge().is_none()
                && on_output(s)
        }) {
            s.layer_shell.bounds = if s.layer_shell.layout.zone < 0 {
                bounds
            } else {
                area
            };
        }

        (area, focus)
    }
}
