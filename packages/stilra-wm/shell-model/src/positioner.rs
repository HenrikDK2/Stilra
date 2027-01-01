//! xdg_positioner: popup placement rules from the client, in logical units,
//! and the placement math in physical pixels.

use wayland_protocols::xdg::shell::server::xdg_positioner::{Request, XdgPositioner};
use wayland_server::{Resource, WEnum};
use wm_core_api::layout::Rect;
use wm_output::scale::Scale;

#[derive(Default, Copy, Clone)]
pub struct Positioner {
    anchor: Rect,
    w: i32,
    h: i32,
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
    /// A positioner without a size cannot place anything.
    #[inline]
    pub fn is_complete(&self) -> bool {
        self.w > 0 && self.h > 0
    }

    /// Records one of the client's rules.
    pub fn apply(&mut self, obj: &XdgPositioner, req: Request) {
        match req {
            Request::SetSize { width, height } if width > 0 && height > 0 => {
                self.w = width;
                self.h = height
            }
            Request::SetAnchorRect {
                x,
                y,
                width,
                height,
            } if width >= 0 && height >= 0 => self.anchor = Rect::new(x, y, width, height),
            Request::SetSize { .. } | Request::SetAnchorRect { .. } => {
                obj.post_error(0u32, "invalid positioner dimensions")
            }
            Request::SetAnchor {
                anchor: WEnum::Value(v),
            } => self.edge = v as u32,
            Request::SetGravity {
                gravity: WEnum::Value(v),
            } => self.gravity = v as u32,
            Request::SetOffset { x, y } => {
                self.dx = x;
                self.dy = y
            }
            Request::SetConstraintAdjustment {
                constraint_adjustment: WEnum::Value(v),
            } => self.adjust = v.bits(),
            _ => {}
        }
    }

    /// Positioner values are logical; placement math runs in physical pixels.
    #[inline]
    pub fn to_physical(self, scale: Scale) -> Self {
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

    #[inline]
    pub fn rect(self, parent: Rect, bounds: Rect) -> Rect {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_half_pixel_popup_anchor_uses_output_edges() {
        let scale = Scale::from_120(138);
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
