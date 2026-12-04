use super::*;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity,
};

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

fn axis(
    origin: i32,
    extent: i32,
    size: i32,
    near: bool,
    far: bool,
    first: i32,
    last: i32,
) -> (i32, i32) {
    let start = if near {
        first.clamp(-extent, extent)
    } else {
        0
    };
    let end = if far { last.clamp(-extent, extent) } else { 0 };
    let span = extent.saturating_sub(start).saturating_sub(end).max(1);
    let length = if size == 0 { span } else { size.min(span) };
    let slack = span - length;
    let offset = match (near, far) {
        (true, false) => 0,
        (false, true) => slack,
        _ => slack / 2,
    };
    (origin.saturating_add(start).saturating_add(offset), length)
}

impl LayerLayout {
    pub fn rect(self, bounds: Rect) -> Rect {
        let [top, right, bottom, left] = self.margin;
        let (x, w) = axis(
            bounds.x,
            bounds.w,
            self.size.0,
            self.anchor.contains(Anchor::Left),
            self.anchor.contains(Anchor::Right),
            left,
            right,
        );
        let (y, h) = axis(
            bounds.y,
            bounds.h,
            self.size.1,
            self.anchor.contains(Anchor::Top),
            self.anchor.contains(Anchor::Bottom),
            top,
            bottom,
        );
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

impl State {
    pub(crate) fn focus_clicked_layer(&mut self) {
        let target = self
            .host
            .over
            .as_ref()
            .and_then(|obj| self.surfaces.iter().find(|s| s.obj == *obj));
        let next = target
            .filter(|s| {
                s.layer.is_some() && s.layer_layout.keyboard == KeyboardInteractivity::OnDemand
            })
            .map(|s| s.id);
        if next != self.demand_focus {
            self.demand_focus = next;
            self.arrange();
        }
    }

    pub(super) fn arrange_layers(&mut self, bounds: Rect) -> Option<u32> {
        let mut area = bounds;
        let mut focus = None;
        let mut priority = None;
        if self.surfaces.iter().any(|s| s.mapped && s.layer.is_some()) {
            for stack in [2, 1, -1, -2] {
                for s in self
                    .surfaces
                    .iter_mut()
                    .filter(|s| s.mapped && s.layer.is_some() && s.stack == stack)
                {
                    let layout = s.layer_layout;
                    if let Some(edge) = layout.exclusive_edge() {
                        s.layer_bounds = area;
                        layout.reserve(&mut area, edge);
                    }
                    let rank = match layout.keyboard {
                        KeyboardInteractivity::Exclusive => (true, stack),
                        KeyboardInteractivity::OnDemand if self.demand_focus == Some(s.id) => {
                            (false, stack)
                        }
                        _ => continue,
                    };
                    if priority.is_none_or(|old| rank >= old) {
                        focus = Some(s.id);
                        priority = Some(rank);
                    }
                }
            }
            for s in self
                .surfaces
                .iter_mut()
                .filter(|s| s.layer.is_some() && s.layer_layout.exclusive_edge().is_none())
            {
                s.layer_bounds = if s.layer_layout.zone < 0 {
                    bounds
                } else {
                    area
                };
            }
        }
        if self.demand_focus != focus {
            self.demand_focus = None;
        }
        self.model.set_usable_area(area);
        focus
    }
}
