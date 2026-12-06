// Backdrop effects limited to a client-set region.
use super::Region;
use crate::scale::Scale;
use crate::state::Surface;
use wayland_server::backend::ObjectId;
use wm_core::layout::Rect;

/// Regions with more rectangles blur their bounding box: splitting them into
/// non-overlapping pieces grows quadratically.
const MAX_RECTS: usize = 256;

/// Blur radius behind a region. The compositor picks it, as the protocol allows;
/// 28 px is the glass blur of the panel design.
pub const REGION_RADIUS: u16 = 28;

enum EffectOwner {
    Ext,
    Kde {
        id: ObjectId,
        staged: Option<Region>,
    },
}

#[derive(Default)]
pub struct BackgroundBlur {
    owner: Option<EffectOwner>,
    pub pending: Option<Region>,
    pub cached: Option<Region>,
    /// Non-overlapping rectangles in surface-local logical coordinates.
    region: Region,
    /// Reused projection for surfaces whose scale differs from one.
    scaled: Vec<Rect>,
    scale: Scale,
    /// Smallest rectangle around the region, in buffer coordinates.
    bounds: Rect,
    /// The region, not a window rule, decides where the blur applies.
    limited: bool,
    /// Changes when the region or its scale changes, expiring cached backdrops.
    pub serial: u32,
}

impl BackgroundBlur {
    /// Same commit boundaries as the buffer: subsurfaces wait in the cache slot.
    pub fn commit_slot(&mut self, subsurface: bool) -> &mut Option<Region> {
        if subsurface {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }

    /// False when the surface already has an ext effect object.
    pub fn claim_ext(&mut self) -> bool {
        match self.owner {
            Some(EffectOwner::Ext) => return false,
            Some(EffectOwner::Kde { .. }) => self.release(),
            None => {}
        }

        self.owner = Some(EffectOwner::Ext);

        true
    }

    pub fn claim_kde(&mut self, id: ObjectId, initial: impl FnOnce() -> Region) {
        if self.owner.is_none() {
            self.owner = Some(EffectOwner::Kde {
                id,
                staged: Some(initial()),
            });
        }
    }

    pub fn kde_staged_mut(&mut self, object: &ObjectId) -> Option<&mut Option<Region>> {
        match &mut self.owner {
            Some(EffectOwner::Kde { id, staged }) if id == object => Some(staged),
            _ => None,
        }
    }

    pub fn unset_kde(&mut self) {
        if matches!(self.owner, Some(EffectOwner::Kde { .. })) {
            self.release();
        }
    }

    /// Removing the object removes the effect on the next commit.
    pub fn release(&mut self) {
        self.owner = None;
        self.pending = Some(Region::default());
    }

    /// True when the visible region changed.
    pub fn apply(&mut self, next: &Region, scale: Scale) -> bool {
        let next = if next.len() > MAX_RECTS {
            let mut single = Region::default();
            single.add(next.iter().fold(Rect::default(), Rect::union));
            single
        } else {
            next.disjoint()
        };

        if next == self.region && scale == self.scale {
            return false;
        }

        self.region = next;
        self.scale = scale;
        self.project();

        true
    }

    pub fn set_scale(&mut self, scale: Scale) {
        if self.scale != scale {
            self.scale = scale;

            if self.is_set() {
                self.project();
            }
        }
    }

    fn project(&mut self) {
        self.scaled.clear();

        if self.scale != Scale::ONE {
            let scale = stilra_scale::Scale::from_units(self.scale.units_120());
            self.scaled.extend(self.region.iter().filter_map(|rect| {
                let (x, w) = scale.physical_span(rect.x, rect.w);
                let (y, h) = scale.physical_span(rect.y, rect.h);
                (w > 0 && h > 0).then_some(Rect::new(x, y, w, h))
            }));
        }

        self.bounds = self.pieces().fold(Rect::default(), Rect::union);
        self.serial = self.serial.wrapping_add(1);
    }

    fn pieces(&self) -> impl Iterator<Item = Rect> + '_ {
        self.region
            .iter()
            .take(if self.scale == Scale::ONE {
                self.region.len()
            } else {
                0
            })
            .chain(self.scaled.iter().copied())
    }

    pub fn is_set(&self) -> bool {
        !self.region.is_empty()
    }

    pub fn set_limited(&mut self, limited: bool) {
        self.limited = limited;
    }
}

impl Surface {
    /// Output-space rectangle around the blur region, clipped to the surface.
    /// Blur samples clamp into it, so what lies beside the region never
    /// changes what is blurred inside it.
    pub fn blur_bounds(&self) -> Option<Rect> {
        let origin = self.buffer_rect();
        let bounds = self.blur.bounds;

        self.blur.limited.then(|| {
            Rect::new(
                origin.x.saturating_add(bounds.x),
                origin.y.saturating_add(bounds.y),
                bounds.w,
                bounds.h,
            )
            .clip(origin)
        })
    }

    pub fn blur_limited(&self) -> bool {
        self.blur.limited
    }

    /// Output-space parts of `area` behind which the backdrop is blurred.
    pub fn blur_pieces(&self, area: Rect) -> impl Iterator<Item = Rect> + '_ {
        let origin = self.buffer_rect();
        self.blur
            .pieces()
            .map(move |r| {
                Rect::new(
                    origin.x.saturating_add(r.x),
                    origin.y.saturating_add(r.y),
                    r.w,
                    r.h,
                )
                .clip(area)
            })
            .filter(|piece| piece.w > 0 && piece.h > 0)
    }

    /// Whether one blurred piece supplies every pixel of `area`.
    pub fn blur_covers(&self, area: Rect) -> bool {
        !self.blur.limited || self.blur_pieces(area).any(|piece| piece == area)
    }

    /// Whether the backdrop is blurred behind this output pixel.
    pub fn blurs_at(&self, x: i32, y: i32) -> bool {
        let Some(bounds) = self.blur_bounds() else {
            return true;
        };

        let point = Rect::new(x, y, 1, 1);

        bounds.clip(point) == point && self.blur_pieces(point).next().is_some()
    }
}
