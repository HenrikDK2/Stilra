use super::{Rect, State, Surface, fill, strips};
use crate::scale::resample::Source;

impl State {
    pub(crate) fn update_outline_corners(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let corners = Corners::from_surface(surface);
        let changed = corners != surface.outline_corners;

        if changed {
            surface.outline_corners = corners;

            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
                self.backdrop.damage(surface.id, rect, &mut self.dirty);
            }
        }

        if surface.popup.is_some() && surface.mapped {
            let content = surface.content();
            let geometry = surface.geometry_rect();

            if changed || (corners.rounded() && (content.w, content.h) != (geometry.w, geometry.h))
            {
                self.position_popups();
            }
        }
    }
}

/// Radius at each corner of the committed client geometry, clockwise from top left.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Corners([i32; 4]);

impl Surface {
    /// Whether corner radii come from the surface's alpha pixels (`Corners::from_surface`).
    pub(crate) fn has_pixel_corners(&self) -> bool {
        !self.force_opaque && (self.top.is_some() || self.xwindow.is_some() || self.popup.is_some())
    }
}

impl Corners {
    fn from_surface(surface: &Surface) -> Self {
        if !surface.alpha
            || surface.force_opaque
            || surface.dma.current.is_some()
            || surface.held.is_some()
            || (surface.top.is_none() && surface.xwindow.is_none() && surface.popup.is_none())
        {
            return Self::default();
        }

        let geometry = surface.geometry_rect();
        let limit = (geometry.w.min(geometry.h) / 2 - 1).min(surface.scale.to_physical(36));

        if limit < 4 {
            return Self::default();
        }

        let pixels = surface.pixels.as_chunks::<4>().0;
        // Vulkan can keep the SHM image unscaled and sample it during composition.
        let native = surface
            .native_scaled_image()
            .zip(surface.scaling.placement.as_ref())
            .map(|(image, placement)| {
                let source = Source {
                    pixels: &image.pixels,
                    width: image.width,
                    height: image.height,
                    ten_bit: false,
                };

                (source, placement)
            });
        let ends = [
            (geometry.x, geometry.y, 1, 1),
            (geometry.x + geometry.w - 1, geometry.y, -1, 1),
            (
                geometry.x + geometry.w - 1,
                geometry.y + geometry.h - 1,
                -1,
                -1,
            ),
            (geometry.x, geometry.y + geometry.h - 1, 1, -1),
        ];

        Self(ends.map(|(x, y, dx, dy)| {
            let alpha = |i, j| {
                let row = y + dy * j;
                let column = x + dx * i;

                if let Some((source, placement)) = &native {
                    return source.sample(placement, (column, row))[3];
                }

                let (row, column) = (row as usize, column as usize);
                surface
                    .solid_rows
                    .get(row)
                    .copied()
                    .flatten()
                    .or_else(|| pixels.get(row * surface.image_w as usize + column).copied())
                    .map_or(0, |pixel| pixel[3])
            };

            let edge = alpha(limit, 0).min(alpha(0, limit));
            let threshold = edge / 2;

            if edge < 32 || alpha(0, 0) >= threshold {
                return 0;
            }

            // A quarter circle crosses the inset diagonal at r * (1 - 1/sqrt(2)).
            (1..=limit / 3 + 1)
                .find(|&d| alpha(d, d) >= threshold)
                .map_or(0, |d| ((d * 341 + 50) / 100).min(limit))
        }))
    }

    pub fn rounded(self) -> bool {
        self.0 != [0; 4]
    }

    pub fn radius(self) -> i32 {
        self.0.into_iter().max().unwrap_or(0)
    }

    pub fn scaled(self, base: Rect, tile: Rect) -> Self {
        if !self.rounded() || base.w <= 0 || base.h <= 0 {
            return self;
        }

        Self(self.0.map(|radius| {
            let radius = i64::from(radius);
            (radius * i64::from(tile.w) / i64::from(base.w))
                .min(radius * i64::from(tile.h) / i64::from(base.h)) as i32
        }))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Outline {
    tile: Rect,
    width: i32,
    corners: Corners,
}

impl Outline {
    pub fn for_surface(surface: &Surface, tile: Rect) -> Self {
        let content = surface.content_in(tile);
        let corners = if surface.outline_corners.rounded()
            && !surface.tiled_outline
            && !surface.force_opaque
            && surface.buffer_rect_in(content).clip(content) == content
            && (content.w, content.h) == (surface.geometry_rect().w, surface.geometry_rect().h)
        {
            surface.outline_corners
        } else {
            Corners::default()
        };

        Self {
            tile,
            width: surface.border_width(),
            corners,
        }
    }

    pub fn rounded(self) -> bool {
        self.corners.rounded()
    }

    pub fn width(self) -> i32 {
        self.width
    }

    pub fn preview(self, source: i32, target: i32) -> Self {
        Self {
            width: (self.width * target / source).max(1),
            ..self
        }
    }

    pub fn animated(self, visual: super::animated::Visual) -> Self {
        Self {
            corners: self.corners.scaled(self.tile, visual.tile),
            tile: visual.tile,
            ..self
        }
    }

    /// The focus indicator handle: a short bar centered in the top border strip.
    pub fn handle_rect(self) -> Rect {
        let width = (self.tile.w / 6).clamp(24, 160).min(self.tile.w);
        // A little taller than the border strip, growing outward into the gap.
        let extra = (self.width / 3).max(1);

        Rect::new(
            self.tile.x + (self.tile.w - width) / 2,
            self.tile.y - extra,
            width,
            self.width + extra,
        )
    }

    /// Damages only what a color change of the border or the handle touches.
    pub fn damage_mark(self, dirty: &mut super::Damage, handle: bool) {
        if handle {
            dirty.add(self.handle_rect());
        } else {
            self.damage_color(dirty);
        }
    }

    pub fn paint_handle(self, frame: &mut [u8], stride: usize, damage: Rect, color: [u8; 4]) {
        if color[3] != 0 {
            fill::blend_rect(frame, stride, self.handle_rect().clip(damage), color);
        }
    }

    pub fn damage_color(self, dirty: &mut super::Damage) {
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
            .0
            .map(|radius| if radius == 0 { 0 } else { radius + self.width })
    }

    fn span(self, y: i32) -> [(i32, i32); 2] {
        let inner = self.tile.inset_by(self.width);
        let [left, right] = extents(inner, self.corners.0, y);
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

    pub fn covers(self, x: i32, y: i32) -> bool {
        let inner = self.tile.inset_by(self.width);
        let outer = self.outer_corners();

        rounded_contains(self.tile, outer, x, y) && !rounded_contains(inner, self.corners.0, x, y)
    }

    pub fn visit<E>(
        self,
        clip: Rect,
        mut paint: impl FnMut(Rect) -> Result<(), E>,
    ) -> Result<(), E> {
        if !self.corners.rounded() {
            for strip in strips(self.tile, self.width) {
                paint(strip.clip(clip))?;
            }

            return Ok(());
        }

        let [tl, tr, br, bl] = self.corners.0;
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

    pub fn paint(self, frame: &mut [u8], stride: usize, damage: Rect, color: [u8; 4]) {
        let Ok::<_, std::convert::Infallible>(()) = self.visit(damage, |rect| {
            fill::blend_rect(frame, stride, rect, color);
            Ok(())
        });
    }
}

fn rounded_contains(rect: Rect, corners: [i32; 4], x: i32, y: i32) -> bool {
    let (left, top) = (x - rect.x, y - rect.y);

    if left < 0 || top < 0 || left >= rect.w || top >= rect.h {
        return false;
    }

    let (right, bottom) = (rect.w - 1 - left, rect.h - 1 - top);

    let corner = match (left <= right, top <= bottom) {
        (true, true) => 0,
        (false, true) => 1,
        (false, false) => 2,
        (true, false) => 3,
    };

    let radius = corners[corner].min(rect.w.min(rect.h) / 2);
    let (x, y) = (left.min(right), top.min(bottom));

    if x >= radius || y >= radius {
        return true;
    }

    let [dx, dy] = [x, y].map(|offset| 2 * i64::from(radius - offset) - 1);
    let radius = i64::from(radius);

    dx * dx + dy * dy <= 4 * radius * radius
}

pub(super) fn extents(rect: Rect, corners: [i32; 4], y: i32) -> [i32; 2] {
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
