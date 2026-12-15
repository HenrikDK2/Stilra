//! xdg_positioner: popup placement rules from the client, in logical units,
//! and the placement math in physical pixels.

use crate::handlers::*;
use std::sync::Mutex;
use wm_core::layout::Rect;

#[derive(Default, Copy, Clone)]
pub struct Positioner {
    anchor: Rect,
    pub(super) w: i32,
    pub(super) h: i32,
    edge: u32,
    gravity: u32,
    dx: i32,
    dy: i32,
    adjust: u32,
}

fn axis(edge: u32, horizontal: bool) -> i64 {
    if horizontal {
        match edge {
            3 | 5 | 6 => -1,
            4 | 7 | 8 => 1,
            _ => 0,
        }
    } else {
        match edge {
            1 | 5 | 7 => -1,
            2 | 6 | 8 => 1,
            _ => 0,
        }
    }
}

impl Positioner {
    /// Positioner values are logical; placement math runs in physical pixels.
    pub(super) fn to_physical(self, scale: crate::scale::Scale) -> Self {
        let anchor = self.anchor;
        let (x, y, w, h) = scale.rect_to_physical((anchor.x, anchor.y, anchor.w, anchor.h));
        let (width, height) = scale.size_to_physical((self.w, self.h));

        Self {
            anchor: Rect::new(x, y, w, h),
            w: width,
            h: height,
            dx: scale.to_physical(self.dx),
            dy: scale.to_physical(self.dy),
            ..self
        }
    }

    pub(super) fn rect(self, parent: Rect, bounds: Rect) -> Rect {
        let coordinate = |horizontal: bool| {
            let (origin, anchor, extent, size, offset, limit) = if horizontal {
                (
                    parent.x,
                    self.anchor.x,
                    self.anchor.w,
                    self.w,
                    self.dx,
                    bounds.w,
                )
            } else {
                (
                    parent.y,
                    self.anchor.y,
                    self.anchor.h,
                    self.h,
                    self.dy,
                    bounds.h,
                )
            };
            let base = i64::from(origin) + i64::from(anchor) + i64::from(offset);
            let mut size = i64::from(size);
            let limit = i64::from(limit);
            let at = |sign| {
                base + (1 + sign * axis(self.edge, horizontal)) * i64::from(extent) / 2
                    - (1 - sign * axis(self.gravity, horizontal)) * size / 2
            };

            let mut x = at(1);
            let bit = if horizontal { 1 } else { 2 };

            if x < 0 || x + size > limit {
                let flipped = at(-1);

                if self.adjust & (bit << 2) != 0 && flipped >= 0 && flipped + size <= limit {
                    x = flipped
                }

                if self.adjust & bit != 0 {
                    x = x.clamp(0, (limit - size).max(0))
                }

                if self.adjust & (bit << 4) != 0 {
                    let right = (x + size).min(limit);
                    x = x.max(0);
                    size = (right - x).max(1);
                }
            }

            (
                x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                size as i32,
            )
        };

        let (x, w) = coordinate(true);
        let (y, h) = coordinate(false);

        Rect::new(x, y, w, h)
    }
}
requests!(
    xdg_positioner::XdgPositioner,
    Mutex<Positioner>,
    |_s, obj, req, data, _init| {
        #[expect(
            clippy::items_after_statements,
            reason = "quality backlog: move local items"
        )]
        {
            let mut p = data
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            use xdg_positioner::Request::*;

            match req {
                SetSize { width, height } if width > 0 && height > 0 => {
                    p.w = width;
                    p.h = height
                }
                SetAnchorRect {
                    x,
                    y,
                    width,
                    height,
                } if width >= 0 && height >= 0 => p.anchor = Rect::new(x, y, width, height),
                SetSize { .. } | SetAnchorRect { .. } => {
                    obj.post_error(0u32, "invalid positioner dimensions")
                }
                SetAnchor {
                    anchor: WEnum::Value(v),
                } => p.edge = v as u32,
                SetGravity {
                    gravity: WEnum::Value(v),
                } => p.gravity = v as u32,
                SetOffset { x, y } => {
                    p.dx = x;
                    p.dy = y
                }
                SetConstraintAdjustment {
                    constraint_adjustment: WEnum::Value(v),
                } => p.adjust = v.bits(),
                _ => {}
            }
        }
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_half_pixel_popup_anchor_uses_output_edges() {
        let scale = crate::scale::Scale::from_120(138);
        let client = stilra_scale::Scale::from_units(138);
        // Client raster spans tie toward positive infinity. The positioner
        // places logical anchors using output edges, tying away from zero.
        assert_eq!(client.physical_span(-10, 1), (-11, 1));
        let popup = Positioner {
            anchor: Rect::new(-10, -10, 1, 1),
            w: 20,
            h: 20,
            edge: 5,    // top left
            gravity: 8, // bottom right
            ..Default::default()
        }
        .to_physical(scale);
        assert_eq!(popup.anchor, Rect::new(-12, -12, 2, 2));
        let parent = Rect::new(10, 20, 80, 80);
        let bounds = Rect::new(0, 0, 100, 100);
        assert_eq!(popup.rect(parent, bounds), Rect::new(-2, 8, 23, 23));
        let slide_x = Positioner { adjust: 1, ..popup };
        assert_eq!(slide_x.rect(parent, bounds), Rect::new(0, 8, 23, 23));
    }
}
