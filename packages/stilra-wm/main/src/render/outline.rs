use super::{Rect, State, Surface, strips};
use crate::handlers::Buffer;
use crate::scale::resample::Source;

impl State {
    /// Detects the committed image's rounded corners; `buffer` is the commit's shm buffer.
    pub(crate) fn update_outline_corners(&mut self, index: usize, buffer: Option<&Buffer>) {
        let corners = self.detect_corners(index, buffer);
        let surface = &mut self.surfaces[index];
        let changed = corners != surface.decoration.corners;

        if changed {
            surface.decoration.corners = corners;

            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
            }
        }

        if surface.popups.xdg.is_some() && surface.mapped {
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

impl Corners {
    /// The committed geometry and how far in from each corner detection probes, or
    /// None when the surface shows no detected corners.
    pub(super) fn probe_area(surface: &Surface) -> Option<(Rect, i32)> {
        if !surface.image.alpha
            || surface.material.force_opaque
            || surface.dma.current.is_some()
            || surface.held.is_some()
            || (surface.window.toplevel.is_none()
                && surface.x.window.is_none()
                && surface.popups.xdg.is_none())
        {
            return None;
        }

        let geometry = surface.geometry_rect();
        let limit = (geometry.w.min(geometry.h) / 2 - 1).min(surface.scale.to_physical(36));

        (limit >= 4).then_some((geometry, limit))
    }

    /// The image pixels `(column, row)` each corner's detection reads: `limit + 1`
    /// square from each geometry corner inward, clockwise from top left.
    pub(super) fn probe_blocks(geometry: Rect, limit: i32) -> [Rect; 4] {
        let (left, top) = (geometry.x, geometry.y);
        let right = geometry.x + geometry.w - 1 - limit;
        let bottom = geometry.y + geometry.h - 1 - limit;
        let side = limit + 1;

        [
            Rect::new(left, top, side, side),
            Rect::new(right, top, side, side),
            Rect::new(right, bottom, side, side),
            Rect::new(left, bottom, side, side),
        ]
    }

    pub(super) fn from_surface(surface: &Surface) -> Self {
        let Some((geometry, limit)) = Self::probe_area(surface) else {
            return Self::default();
        };

        let pixels = surface.image.pixels.as_chunks::<4>().0;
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

        Self::detect(geometry, limit, |column, row| {
            if let Some((source, placement)) = &native {
                return source.sample(placement, (column, row))[3];
            }

            let (row, column) = (row as usize, column as usize);
            surface
                .image
                .solid_rows
                .get(row)
                .copied()
                .flatten()
                .or_else(|| pixels.get(row * surface.image.w as usize + column).copied())
                .map_or(0, |pixel| pixel[3])
        })
    }

    /// Radii from `alpha(column, row)` of image pixels inside `probe_blocks`.
    pub(super) fn detect(geometry: Rect, limit: i32, alpha: impl Fn(i32, i32) -> u8) -> Self {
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
            let alpha = |i, j| alpha(x + dx * i, y + dy * j);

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
        let [tl, tr, br, bl] = self.corners.0;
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

    pub fn animated(self, visual: super::animated::Visual) -> Self {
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
    pub fn damage_mark(self, dirty: &mut super::Damage, handle: bool) {
        if handle {
            dirty.add(self.handle_rect());
        } else {
            self.damage_color(dirty);
        }
    }

    pub fn damage_color(self, dirty: &mut super::Damage) {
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
