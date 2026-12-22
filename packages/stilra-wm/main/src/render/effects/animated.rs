//! Where a surface shows its blurred backdrop while an animation moves it.
use crate::render::animated::Placement;
use crate::state::Surface;
use wm_core::layout::Rect;

impl Surface {
    /// Output part of the image, where this frame draws it: the filtered backdrop shows
    /// there. None for a surface that draws nowhere.
    pub(crate) fn backdrop_shown(&self) -> Option<Rect> {
        let place = Placement::of(self)?;

        Some(place.image.clip(place.content))
    }

    /// Everything a cached backdrop has to cover until the surface arrives: where it is
    /// drawn and where it will rest, or its whole path when it slides across an output.
    /// Within one animation this only shrinks, so a cache filtered once stays usable.
    pub(crate) fn backdrop_extent(&self) -> Option<Rect> {
        let shown = self.backdrop_shown()?;
        let Some(visual) = self.visual else {
            return Some(shown);
        };
        let rest = self.rect.map(|_| self.buffer_rect().clip(self.content()));
        let extent = rest.map_or(shown, |rest| shown.union(rest));

        Some(match visual.clip {
            Some(output) => Rect::new(output.x, extent.y, output.w, extent.h),
            None => extent,
        })
    }

    /// Output parts of `area` behind which the backdrop is blurred, where this frame draws
    /// the surface.
    pub(crate) fn drawn_blur_pieces(&self, area: Rect) -> impl Iterator<Item = Rect> + '_ {
        let (buffer, image) = self.drawn_image();

        self.material
            .blur
            .pieces_at(buffer, buffer)
            .map(move |piece| crate::animation::map(piece, buffer, image).clip(area))
            .filter(|piece| piece.w > 0 && piece.h > 0)
    }

    /// Bounds that blur samples clamp into until the surface arrives (`blur_bounds`).
    pub(crate) fn blur_extent(&self) -> Option<Rect> {
        let rest = self.blur_bounds()?;

        if self.visual.is_none() {
            return Some(rest);
        }

        let (buffer, image) = self.drawn_image();
        let drawn = crate::animation::map(rest, buffer, image);

        Some(if self.rect.is_some() {
            drawn.union(rest)
        } else {
            drawn
        })
    }

    /// The buffer in the layout and as this frame draws it.
    fn drawn_image(&self) -> (Rect, Rect) {
        let buffer = self.buffer_rect();
        let image = Placement::of(self).map_or(buffer, |place| place.image);

        (buffer, image)
    }
}
