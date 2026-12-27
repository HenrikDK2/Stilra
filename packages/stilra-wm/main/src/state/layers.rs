use super::*;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity,
};

impl Surface {
    /// `Some(exclusive)` for a layer surface, `None` for other roles.
    pub(crate) fn layer_exclusive(&self) -> Option<bool> {
        self.layer_shell
            .role
            .is_some()
            .then(|| self.exclusive_keyboard())
    }

    pub(crate) fn exclusive_keyboard(&self) -> bool {
        self.layer_shell.layout.keyboard == KeyboardInteractivity::Exclusive
    }

    pub(crate) fn is_notification(&self) -> bool {
        self.layer_shell.role.is_some()
            && self.layer_shell.namespace == wm_core::config::NOTIFICATIONS_LAYER
    }

    pub(crate) fn is_panel(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "panel"
    }

    pub(crate) fn is_wallpaper(&self) -> bool {
        self.layer_shell.role.is_some() && self.layer_shell.namespace == "wallpaper"
    }

    pub(super) fn arranged_layer_rect(&self) -> Rect {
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LayerLayout {
    pub stack: i8,
    pub anchor: Anchor,
    pub size: (i32, i32),
    pub margin: [i32; 4],
    pub zone: i32,
    pub keyboard: KeyboardInteractivity,
}

impl Default for LayerLayout {
    fn default() -> Self {
        Self {
            stack: 0,
            anchor: Anchor::empty(),
            size: (0, 0),
            margin: [0; 4],
            zone: 0,
            keyboard: KeyboardInteractivity::None,
        }
    }
}

impl LayerLayout {
    /// Layer shell sizes, margins and exclusive zone are logical; placement
    /// runs in physical pixels. A size of 0 (stretch) and zone -1 keep meaning.
    pub fn to_physical(self, scale: crate::scale::Scale) -> Self {
        let zone = if self.zone > 0 {
            scale.to_physical(self.zone)
        } else {
            self.zone
        };

        Self {
            size: scale.size_to_physical(self.size),
            margin: self.margin.map(|margin| scale.to_physical(margin)),
            zone,
            ..self
        }
    }
}

/// One screen axis of the bounds a layer surface is placed in.
struct Axis {
    origin: i32,
    extent: i32,
}

/// How a layer surface is attached along one axis.
struct Attachment {
    size: i32,
    near: bool,
    far: bool,
    near_margin: i32,
    far_margin: i32,
}

impl Axis {
    fn place(&self, attachment: Attachment) -> (i32, i32) {
        let extent = self.extent;

        let start = if attachment.near {
            attachment.near_margin.clamp(-extent, extent)
        } else {
            0
        };

        let end = if attachment.far {
            attachment.far_margin.clamp(-extent, extent)
        } else {
            0
        };
        let span = extent.saturating_sub(start).saturating_sub(end).max(1);

        let length = if attachment.size == 0 {
            span
        } else {
            attachment.size.min(span)
        };
        let slack = span - length;

        let offset = match (attachment.near, attachment.far) {
            (true, false) => 0,
            (false, true) => slack,
            _ => slack / 2,
        };

        (
            self.origin.saturating_add(start).saturating_add(offset),
            length,
        )
    }
}

impl LayerLayout {
    pub fn rect(self, bounds: Rect) -> Rect {
        let [top, right, bottom, left] = self.margin;
        let (x, w) = Axis {
            origin: bounds.x,
            extent: bounds.w,
        }
        .place(Attachment {
            size: self.size.0,
            near: self.anchor.contains(Anchor::Left),
            far: self.anchor.contains(Anchor::Right),
            near_margin: left,
            far_margin: right,
        });
        let (y, h) = Axis {
            origin: bounds.y,
            extent: bounds.h,
        }
        .place(Attachment {
            size: self.size.1,
            near: self.anchor.contains(Anchor::Top),
            far: self.anchor.contains(Anchor::Bottom),
            near_margin: top,
            far_margin: bottom,
        });

        Rect::new(x, y, w, h)
    }

    fn exclusive_edge(self) -> Option<Anchor> {
        if self.zone <= 0 {
            return None;
        }

        let vertical = Anchor::Top | Anchor::Bottom;
        let horizontal = Anchor::Left | Anchor::Right;

        for (edge, perpendicular) in [
            (Anchor::Top, horizontal),
            (Anchor::Bottom, horizontal),
            (Anchor::Left, vertical),
            (Anchor::Right, vertical),
        ] {
            if self.anchor == edge || self.anchor == edge | perpendicular {
                return Some(edge);
            }
        }
        None
    }

    fn reserve(self, area: &mut Rect, edge: Anchor) {
        let (origin, extent, margin, leading) = match edge {
            Anchor::Top => (&mut area.y, &mut area.h, self.margin[0], true),
            Anchor::Bottom => (&mut area.y, &mut area.h, self.margin[2], false),
            Anchor::Left => (&mut area.x, &mut area.w, self.margin[3], true),
            Anchor::Right => (&mut area.x, &mut area.w, self.margin[1], false),
            _ => return,
        };

        let reserved = self.zone.saturating_add(margin).clamp(0, *extent - 1);
        *extent -= reserved;

        if leading {
            *origin += reserved;
        }
    }
}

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

impl State {
    /// A mapped exclusive-keyboard screenshot overlay. Other clients cannot take focus
    /// from it: activation requests only mark urgency, and X11 focus requests do the same.
    pub(crate) fn screenshot_overlay_active(&self) -> bool {
        self.surfaces.iter().any(|s| {
            s.mapped
                && s.layer_shell.role.is_some()
                && s.layer_shell.namespace == "screenshot"
                && s.exclusive_keyboard()
        })
    }

    pub(crate) fn focus_clicked_layer(&mut self) {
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

    /// Places layer surfaces on their outputs, reserves their exclusive
    /// zones from each monitor's usable area and returns the layer surface
    /// that takes keyboard focus, if any: of equals the one on the focused monitor.
    pub(super) fn arrange_layers(&mut self) -> Option<u32> {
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

    /// Layer surfaces of output `index`: returns its usable area and its
    /// keyboard focus candidate with rank.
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
