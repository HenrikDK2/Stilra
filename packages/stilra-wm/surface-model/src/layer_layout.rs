//! A layer surface's committed layout and where it places the surface. No `State`.

use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_shell_v1::Layer;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity,
};
use wm_core_api::layout::Rect;
use wm_output::scale::Scale;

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
    #[inline]
    #[must_use]
    pub fn to_physical(self, scale: Scale) -> Self {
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
    #[inline]
    #[must_use]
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

    #[must_use]
    pub fn exclusive_edge(self) -> Option<Anchor> {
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

    pub fn reserve(self, area: &mut Rect, edge: Anchor) {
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

/// Where a layer surface stacks against windows at 0.
#[inline]
pub fn stack(layer: Layer) -> i8 {
    use Layer::*;

    match layer {
        Background => -2,
        Bottom => -1,
        Overlay => 2,
        _ => 1,
    }
}
