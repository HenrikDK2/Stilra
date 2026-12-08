//! Software drawing of animated windows: the buffer scaled into its animated
//! tile, blended at the animation's opacity, plus the border.

use super::{Rect, Surface, outline::Outline};
pub(crate) use crate::animation::Visual;
use crate::animation::nearest_samples;
use stilra_sys::opacity::Backdrop;

/// A window image in its logical (unanimated) geometry.
pub(crate) struct Picture<'a> {
    pub pixels: &'a [u8],
    pub solid: Option<[u8; 4]>,
    /// Rows of one color, which `pixels` may not hold (`Surface::solid_rows`).
    pub solid_rows: &'a [Option<[u8; 4]>],
    pub width: i32,
    pub height: i32,
    pub alpha: bool,
    pub multiplier: u32,
    /// Logical buffer rectangle.
    pub buffer: Rect,
    /// Logical content rectangle the buffer is clipped to.
    pub content: Rect,
    /// Straight RGBA border color, if the window has a border.
    pub border: Option<[u8; 4]>,
    /// Focus indicator handle color (straight RGBA, alpha 0 when hidden).
    pub handle: [u8; 4],
    pub outline: Outline,
}

impl<'a> Picture<'a> {
    /// The surface laid out in tile `base`; windows sliding out keep no tile.
    pub(crate) fn of(surface: &'a Surface, base: Rect) -> Self {
        let content = surface.content_in(base);

        Self {
            pixels: &surface.pixels,
            solid: surface.solid_pixel,
            solid_rows: &surface.solid_rows,
            width: surface.image_w,
            height: surface.image_h,
            alpha: surface.alpha,
            multiplier: surface.alpha_modifier.current(),
            buffer: surface.buffer_rect_in(content),
            content,
            border: surface.border.then_some(surface.border_color),
            handle: surface.handle_color,
            outline: Outline::for_surface(surface, base),
        }
    }

    /// Opaque content the animated paint is guaranteed to overwrite.
    pub(super) fn opaque_cover(&self, visual: Visual, damage: Rect) -> Rect {
        if visual.opacity != 100 || self.alpha || self.multiplier != u32::MAX || !self.complete() {
            return Rect::default();
        }

        let (source, target) = self.paint_rects(visual);

        if source.is_empty() {
            return Rect::default();
        }

        target.clip(damage)
    }

    /// Coordinate spaces for mapping the image and its clip into the visual.
    /// Retiling keeps the outline at its physical width, so scale the content
    /// between the inner edges of the base and animated tiles.
    fn content_space(&self, visual: Visual) -> (Rect, Rect) {
        if visual.stretch && self.border.is_some() {
            (self.content, visual.tile.inset_by(self.outline.width()))
        } else {
            (visual.base, visual.tile)
        }
    }

    /// Image-local source and output destination for software painting.
    fn paint_rects(&self, visual: Visual) -> (Rect, Rect) {
        let (base, tile) = self.content_space(visual);
        let resized = (self.width, self.height) != (self.content.w, self.content.h);

        if visual.stretch && resized {
            let source = Rect::new(0, 0, self.width, self.height);
            let target = crate::animation::map(self.content, base, tile);
            return (source, target);
        }

        let shown = self.buffer.clip(self.content);
        let source = Rect::new(
            shown.x - self.buffer.x,
            shown.y - self.buffer.y,
            shown.w,
            shown.h,
        );
        let target = crate::animation::map(shown, base, tile);

        (source, target)
    }

    pub(crate) fn complete(&self) -> bool {
        self.width > 0
            && self.height > 0
            && (self.solid.is_some()
                || self.pixels.len() >= self.width as usize * self.height as usize * 4)
    }
}

/// Where a GPU scene draws a window this frame, animated or not.
pub(crate) struct Placement {
    pub tile: Rect,
    /// Content clip on screen.
    pub content: Rect,
    /// Rectangle the whole buffer is stretched over.
    pub image: Rect,
    /// Animation opacity, 0.0..=1.0; window effects multiply on top.
    pub opacity: f32,
    /// Premultiplied RGBA border color.
    pub border: Option<[f32; 4]>,
    pub(super) outline: Outline,
}

impl Placement {
    pub(crate) fn of(surface: &Surface) -> Option<Self> {
        let Some(visual) = surface.visual else {
            let tile = surface.rect?;
            let picture = Picture::of(surface, tile);

            return Some(Self {
                tile,
                content: picture.content,
                image: picture.buffer,
                opacity: 1.0,
                border: picture.border.map(|color| premultiplied(color, 1.0)),
                outline: picture.outline,
            });
        };

        Some(Self::animated(&Picture::of(surface, visual.base), visual))
    }

    /// Where `picture` draws as `visual`: a moving window or a closing snapshot.
    pub(crate) fn animated(picture: &Picture<'_>, visual: Visual) -> Self {
        let (base, tile) = picture.content_space(visual);
        let resized = (picture.width, picture.height) != (picture.content.w, picture.content.h);
        let content = crate::animation::map(picture.content, base, tile);

        let image = if visual.stretch && resized {
            content
        } else {
            crate::animation::map(picture.buffer, base, tile)
        };

        let opacity = f32::from(visual.opacity) / 100.0;

        Self {
            tile: visual.tile,
            content,
            image,
            opacity,
            border: picture.border.map(|color| premultiplied(color, opacity)),
            outline: picture.outline.animated(visual),
        }
    }
}

/// Straight 8-bit RGBA at `opacity` as premultiplied float RGBA.
fn premultiplied(color: [u8; 4], opacity: f32) -> [f32; 4] {
    let alpha = f32::from(color[3]) / 255.0 * opacity;
    let [r, g, b, _] = color.map(|c| f32::from(c) / 255.0 * alpha);

    [r, g, b, alpha]
}

/// Buffers reused across frames so drawing does not allocate per frame.
#[derive(Default)]
pub(crate) struct Scratch {
    columns: Vec<usize>,
    row: Vec<[u8; 4]>,
    samples: stilra_sys::opacity::SampledRow,
}

/// Draws `picture` as `visual` (at `visual.opacity`) inside `damage`. The frame under `damage` must
/// already hold whatever lies beneath.
pub(crate) fn paint(
    frame: &mut [u8],
    stride: usize,
    picture: &Picture<'_>,
    visual: Visual,
    damage: Rect,
    scratch: &mut Scratch,
) {
    paint_picture::<false>(frame, stride, picture, visual, damage, scratch);
}

pub(super) fn paint_ghost(
    frame: &mut [u8],
    stride: usize,
    picture: &Picture<'_>,
    visual: Visual,
    damage: Rect,
    scratch: &mut Scratch,
) {
    paint_picture::<true>(frame, stride, picture, visual, damage, scratch);
}

fn paint_picture<const GHOST: bool>(
    frame: &mut [u8],
    stride: usize,
    picture: &Picture<'_>,
    visual: Visual,
    damage: Rect,
    scratch: &mut Scratch,
) {
    let opacity = visual.opacity;

    if let Some(color) = picture.border {
        let alpha = (u16::from(color[3]) * u16::from(opacity) / 100) as u8;
        let outline = picture.outline.animated(visual);
        outline.paint(frame, stride, damage, [color[0], color[1], color[2], alpha]);

        let [r, g, b, a] = picture.handle;
        let alpha = (u16::from(a) * u16::from(opacity) / 100) as u8;
        outline.paint_handle(frame, stride, damage, [r, g, b, alpha]);
    }

    let (source, target) = picture.paint_rects(visual);
    let area = target.clip(damage);

    if area.w <= 0 || area.h <= 0 || source.w <= 0 || source.h <= 0 || !picture.complete() {
        return;
    }

    if GHOST
        && target.w != source.w
        && opacity < 100
        && !picture.alpha
        && picture.multiplier == u32::MAX
        && picture.solid.is_none()
        && picture.solid_rows.is_empty()
    {
        scratch.paint_sampled_opaque((frame, stride), picture, (source, target), area, opacity);
        return;
    }

    let same_width = target.w == source.w;
    let same_height = target.h == source.h;
    let first_column = (source.x + area.x - target.x) as usize;

    // Nearest source column for each destination column, sampled at pixel centers.
    if !same_width {
        scratch.columns.clear();
        scratch.columns.extend((area.x..area.x + area.w).map(|x| {
            let column = sample(x - target.x, target.w, source.w);
            (source.x + column) as usize
        }));
    }

    if !same_width || !picture.solid_rows.is_empty() {
        scratch.row.resize(area.w as usize, [0; 4]);
    }

    let source_stride = picture.width as usize;
    let pixels = picture.pixels.as_chunks::<4>().0;
    let full = opacity == 100 && picture.multiplier == u32::MAX;

    // Source row held in `scratch.row`; stretched rows repeat, so each gathers once.
    let mut gathered = None;

    for y in area.y..area.y + area.h {
        let offset = y - target.y;
        let source_row = (source.y
            + if same_height {
                offset
            } else {
                sample(offset, target.h, source.h)
            }) as usize;
        let solid = picture.solid_rows.get(source_row).copied().flatten();

        let line: &[[u8; 4]] = if let Some(color) = solid {
            if gathered != Some(source_row) {
                scratch.row.fill(color);
                gathered = Some(source_row);
            }

            &scratch.row
        } else {
            let row = &pixels[source_row * source_stride..(source_row + 1) * source_stride];

            if same_width {
                &row[first_column..first_column + area.w as usize]
            } else {
                if gathered != Some(source_row) {
                    for (out, &column) in scratch.row.iter_mut().zip(&scratch.columns) {
                        *out = row[column];
                    }

                    gathered = Some(source_row);
                }

                &scratch.row
            }
        };

        let start = (y as usize * stride + area.x as usize) * 4;
        let dest = frame[start..start + area.w as usize * 4]
            .as_chunks_mut::<4>()
            .0;

        if full && !picture.alpha {
            dest.copy_from_slice(line);
        } else if full {
            stilra_sys::memory::blend_argb(dest, line, None);
        } else {
            crate::handlers::alpha_modifier::blend(
                dest,
                line,
                Backdrop::Frame,
                opacity,
                picture.multiplier,
                picture.alpha,
            );
        }
    }
}

impl Scratch {
    fn paint_sampled_opaque(
        &mut self,
        (frame, stride): (&mut [u8], usize),
        picture: &Picture<'_>,
        (source, target): (Rect, Rect),
        area: Rect,
        opacity: u8,
    ) {
        let width = picture.width as usize;
        let columns = nearest_samples(area.x - target.x, area.w, target.w, source.w);
        self.samples
            .prepare(width, columns.map(|x| source.x as usize + x));
        let rows = nearest_samples(area.y - target.y, area.h, target.h, source.h);
        let pixels = picture.pixels.as_chunks::<4>().0;

        for (y, row) in (area.y..).zip(rows) {
            let first = (source.y as usize + row) * width;
            let destination = (y as usize * stride + area.x as usize) * 4;
            let row = &mut frame[destination..][..area.w as usize * 4];
            self.samples.blend(
                row.as_chunks_mut::<4>().0,
                &pixels[first..][..width],
                opacity,
            );
        }
    }
}

/// Extent painted beneath an animated layer in damage `r`. With nothing painted
/// yet, `r` is cleared to the background first so the layer can blend over it.
pub(super) fn beneath(
    frame: &mut [u8],
    stride: usize,
    damage: Rect,
    painted: Option<Rect>,
    background: [u8; 4],
) -> Rect {
    painted.unwrap_or_else(|| {
        super::fill(frame, stride, damage, background);
        damage
    })
}

/// Source index for destination offset `offset` when `target` pixels show
/// `source` pixels.
fn sample(offset: i32, target: i32, source: i32) -> i32 {
    let scaled = (i64::from(offset) * 2 + 1) * i64::from(source) / (i64::from(target.max(1)) * 2);

    (scaled as i32).clamp(0, source - 1)
}
