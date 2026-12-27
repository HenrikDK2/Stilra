//! Inputs for drawing animated windows: the buffer as a picture and its placement
//! in the animated tile.

use super::{Rect, Surface, outline::Outline};
pub(crate) use crate::animation::Visual;

/// A window image in its logical (unanimated) geometry.
pub(crate) struct Picture<'a> {
    pub pixels: &'a [u8],
    pub solid: Option<[u8; 4]>,
    /// Rows of one color, which `pixels` may not hold (`SurfaceImage::solid_rows`).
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
    pub outline: Outline,
}

impl<'a> Picture<'a> {
    /// The surface laid out in tile `base`; windows sliding out keep no tile.
    pub(crate) fn of(surface: &'a Surface, base: Rect) -> Self {
        let content = surface.content_in(base);

        Self {
            pixels: &surface.image.pixels,
            solid: surface.image.solid_pixel,
            solid_rows: &surface.image.solid_rows,
            width: surface.image.w,
            height: surface.image.h,
            alpha: surface.image.alpha,
            multiplier: surface.hints.alpha_modifier.current(),
            buffer: surface.buffer_rect_in(content),
            content,
            border: surface
                .decoration
                .border
                .then_some(surface.decoration.border_color),
            outline: Outline::for_surface(surface, base),
        }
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

    pub(crate) fn complete(&self) -> bool {
        self.width > 0
            && self.height > 0
            && (self.solid.is_some()
                || self.pixels.len() >= self.width as usize * self.height as usize * 4)
    }
}

/// Where a GPU scene draws a window this frame, animated or not.
#[derive(Clone, Copy)]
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
            tile: visual.visible(),
            content: content.clip(visual.visible()),
            image,
            opacity,
            border: picture.border.map(|color| premultiplied(color, opacity)),
            outline: picture.outline.animated(visual),
        }
    }
}

/// Reuses an empty vector's allocation when only the reference lifetime changes.
pub(super) fn reuse_vec<T, U>(mut vec: Vec<T>) -> Vec<U> {
    vec.clear();
    vec.into_iter().map(|_| unreachable!()).collect()
}

/// Straight 8-bit RGBA at `opacity` as premultiplied float RGBA.
fn premultiplied(color: [u8; 4], opacity: f32) -> [f32; 4] {
    let alpha = f32::from(color[3]) / 255.0 * opacity;
    let [r, g, b, _] = color.map(|c| f32::from(c) / 255.0 * alpha);

    [r, g, b, alpha]
}

/// Commits can arrive while a slide is held still. Repaint and backdrop
/// invalidation must then follow the drawn image even without a motion tick.
pub(crate) fn project_damage(surface: &Surface, mut add: impl FnMut(Rect)) {
    if surface.damage.is_empty() {
        return;
    }
    let (image, clip) = if surface.visual.is_some() {
        let Some(place) = Placement::of(surface) else {
            return;
        };
        let clip = place.content.clip(place.tile);
        if (place.image.w, place.image.h) != (surface.image.w, surface.image.h) {
            // Resampling may affect adjacent pixels beyond a rounded patch.
            add(place.image.clip(clip));
            return;
        }
        (place.image, clip)
    } else if surface.rect.is_some() {
        (surface.buffer_rect(), surface.content())
    } else {
        return;
    };

    for local in surface.damage.iter() {
        let rect = Rect::new(
            image.x.saturating_add(local.x),
            image.y.saturating_add(local.y),
            local.w,
            local.h,
        );
        add(rect.clip(clip));
    }
}
