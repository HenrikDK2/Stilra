//! Where a window's border and focus handle are, and the damage a change of them causes.

use crate::Surface;
use wm_core_api::damage::{Damage, Decorated};
use wm_core_api::layout::{Rect, strips};
use wm_surface_model::look::Corners;
use wm_view_model::animation_path::Visual;

impl Decorated for Surface {
    fn damage_decoration(&self, tile: Rect, damage: &mut Damage) {
        Outline::for_surface(self, tile).damage_mark(damage, true);
    }
}

#[derive(Clone, Copy)]
pub struct Outline {
    tile: Rect,
    width: i32,
    handle_height: i32,
    corners: Corners,
}

impl Outline {
    pub fn for_surface(surface: &Surface, tile: Rect) -> Self {
        let content = surface.content_in(tile);
        let corners = if surface.decoration.corners.rounded()
            && !surface.decoration.tiled_outline
            && !surface.material.force_opaque
            && surface.buffer_rect_in(content).clip(content) == content
            && (content.w, content.h) == (surface.geometry_rect().w, surface.geometry_rect().h)
        {
            surface.decoration.corners
        } else {
            Corners::default()
        };

        let stroke = surface.decoration_stroke_width();

        Self {
            tile,
            width: surface.border_width(),
            handle_height: stroke + (stroke / 3).max(1),
            corners,
        }
    }

    pub fn rounded(self) -> bool {
        self.corners.rounded()
    }

    pub fn width(self) -> i32 {
        self.width
    }

    /// Actual stroke width and clockwise inner radii used by `visit`.
    pub fn shape(self) -> [i32; 5] {
        if self.width == 0 {
            return [0; 5];
        }

        let [tl, tr, br, bl] = self.corners.radii();
        [self.width, tl, tr, br, bl]
    }

    pub fn preview(self, source: i32, target: i32) -> Self {
        Self {
            width: if self.width == 0 {
                0
            } else {
                (self.width * target / source).max(1)
            },
            ..self
        }
    }

    pub fn animated(self, visual: Visual) -> Self {
        Self {
            corners: self.corners.scaled(self.tile, visual.tile),
            tile: visual.tile,
            ..self
        }
    }

    /// The focus indicator handle: a short bar over the top of the window.
    pub fn handle_rect(self) -> Rect {
        let width = (self.tile.w / 6).clamp(24, 160).min(self.tile.w);

        Rect::new(
            self.tile.x + (self.tile.w - width) / 2,
            self.tile.y,
            width,
            self.handle_height.min(self.tile.h),
        )
    }

    /// Damages only what a color change of the border or the handle touches.
    pub fn damage_mark(self, dirty: &mut Damage, handle: bool) {
        if handle {
            dirty.add(self.handle_rect());
        } else {
            self.damage_color(dirty);
        }
    }

    pub fn damage_color(self, dirty: &mut Damage) {
        if self.width == 0 {
            return;
        }

        dirty.borders(self.tile, self.width);
        let [tl, tr, br, bl] = self.outer_corners();
        let Rect { x, y, w, h } = self.tile;

        for area in [
            Rect::new(x, y, tl, tl),
            Rect::new(x + w - tr, y, tr, tr),
            Rect::new(x + w - br, y + h - br, br, br),
            Rect::new(x, y + h - bl, bl, bl),
        ] {
            if !area.is_empty() {
                dirty.add(area.clip(self.tile));
            }
        }
    }

    fn outer_corners(self) -> [i32; 4] {
        self.corners
            .radii()
            .map(|radius| if radius == 0 { 0 } else { radius + self.width })
    }

    fn span(self, y: i32) -> [(i32, i32); 2] {
        let inner = self.tile.inset_by(self.width);
        let [left, right] = extents(inner, self.corners.radii(), y);
        let [start, end] = extents(self.tile, self.outer_corners(), y);

        if y < inner.y || y >= inner.y + inner.h {
            [(start, end), (end, end)]
        } else {
            [
                (start, left.clamp(start, end)),
                (right.clamp(start, end), end),
            ]
        }
    }

    pub fn visit<E>(
        self,
        clip: Rect,
        mut paint: impl FnMut(Rect) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.width == 0 {
            return Ok(());
        }

        if !self.corners.rounded() {
            for strip in strips(self.tile, self.width) {
                paint(strip.clip(clip))?;
            }

            return Ok(());
        }

        let [tl, tr, br, bl] = self.corners.radii();
        let cap = self.tile.h / 2;
        let top = self.tile.y + (tl.max(tr) + self.width).min(cap);
        let bottom = self.tile.y + self.tile.h - (bl.max(br) + self.width).min(cap);
        let clip = self.tile.clip(clip);
        let mut band = |from: i32, to: i32| {
            for y in from.max(clip.y)..to.min(clip.y + clip.h) {
                for (start, end) in self.span(y) {
                    if start < end {
                        paint(Rect::new(start, y, end - start, 1).clip(clip))?;
                    }
                }
            }

            Ok(())
        };

        band(self.tile.y, top)?;
        band(bottom, self.tile.y + self.tile.h)?;

        let middle = clip.clip(Rect::new(self.tile.x, top, self.tile.w, bottom - top));

        for x in [self.tile.x, self.tile.x + self.tile.w - self.width] {
            paint(Rect::new(x, middle.y, self.width, middle.h).clip(middle))?;
        }

        Ok(())
    }
}

pub fn extents(rect: Rect, corners: [i32; 4], y: i32) -> [i32; 2] {
    let [tl, tr, br, bl] = corners.map(|r| r.min(rect.w.min(rect.h) / 2).max(0));
    let top = y - rect.y;
    let bottom = rect.y + rect.h - 1 - y;
    let left = arc_inset(tl, top).max(arc_inset(bl, bottom));
    let right = arc_inset(tr, top).max(arc_inset(br, bottom));

    [rect.x + left, rect.x + rect.w - right]
}

fn arc_inset(radius: i32, row: i32) -> i32 {
    if row < 0 || row >= radius {
        return 0;
    }

    let radius = f64::from(radius);
    let dy = radius - f64::from(row) - 0.5;

    (radius - (radius * radius - dy * dy).sqrt()).round() as i32
}
