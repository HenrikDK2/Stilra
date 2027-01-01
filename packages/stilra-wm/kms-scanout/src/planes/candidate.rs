//! Scanout candidates: which plane could show a surface if its buffer had a format the
//! plane accepts. Feeds the per-surface linux-dmabuf feedback's SCANOUT tranche.
use super::{Format, Layer, PlaneCaps, PlaneModel, Planner, Slot, overlaps};
use std::borrow::Cow;
use wm_core_api::layout::Rect;

/// The plane a surface is a candidate for and the formats that plane accepts.
///
/// The formats are borrowed from the plane unless it refused one of them: this is asked
/// per watched surface and frame, so the common case does not allocate.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Candidate<'a> {
    pub slot: Slot,
    pub formats: Cow<'a, [Format]>,
}

impl PlaneModel {
    /// The caps of the plane `layer` would take but for its buffer format; the layers
    /// above it, topmost first, must not overlap it when it takes an overlay.
    fn candidate_slot(
        &self,
        bounds: Rect,
        layer: &Layer,
        above: &[Layer],
    ) -> Option<(Slot, &PlaneCaps)> {
        if !(layer.dmabuf && layer.plain && layer.opaque) || layer.rect.is_empty() {
            return None;
        }

        // The ignored format makes `fits` test the geometry and the rest only.
        let fits = |slot, caps: &PlaneCaps| {
            let same_size = layer.source == (layer.rect.w, layer.rect.h);
            (caps.scale || same_size)
                && layer.rect.w <= caps.max_size.0
                && layer.rect.h <= caps.max_size.1
                && (layer.yuv.is_none()
                    || matches!(slot, Slot::Overlay(_)) && layer.yuv == caps.yuv)
        };

        if layer.rect == bounds && layer.yuv.is_none() {
            return fits(Slot::Primary, &self.primary).then_some((Slot::Primary, &self.primary));
        }

        if above.iter().any(|other| overlaps(other.rect, layer.rect)) {
            return None;
        }

        (0..self.overlays.len().min(super::MAX_OVERLAYS))
            .map(|index| (Slot::Overlay(index as u8), &self.overlays[index]))
            .find(|&(slot, caps)| fits(slot, caps))
    }
}

impl Planner {
    /// The scanout candidacy of surface `id` in the last frame: `None` when no plane
    /// could show it however it is allocated.
    #[inline]
    pub fn candidate(&self, id: u32) -> Option<Candidate<'_>> {
        let index = self.layers.iter().position(|layer| layer.id == id)?;
        let (below, above) = self.layers.split_at(index + 1);
        let (slot, caps) = self
            .model
            .candidate_slot(self.bounds, below.last()?, above)?;

        let accepted = |format: &Format| !self.model.rejected.contains(&(slot, *format));
        let formats = if caps.formats.iter().all(accepted) {
            Cow::Borrowed(caps.formats.as_slice())
        } else {
            Cow::Owned(caps.formats.iter().copied().filter(accepted).collect())
        };

        Some(Candidate { slot, formats })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn layer(id: u32, rect: Rect, dmabuf: bool) -> Layer {
        Layer {
            yuv: None,
            id,
            rect,
            source: (rect.w, rect.h),
            format: Format::linear(b"AB48"),
            opaque: true,
            plain: true,
            dmabuf,
        }
    }

    fn planner(layers: &[Layer]) -> Box<Planner> {
        let mut planner = Planner::new("default".parse().unwrap());
        let cursor = super::super::Cursor {
            rect: Rect::new(0, 0, 8, 8),
            format: Format::linear(b"AR24"),
        };
        planner
            .begin()
            .extend(layers.iter().map(|l| Layer { ..*l }));
        planner.finish(Rect::new(0, 0, 100, 100), cursor, 0);
        planner
    }

    #[test]
    fn fullscreen_dmabuf_is_a_primary_candidate_even_with_an_unaccepted_format() {
        let planner = planner(&[layer(1, Rect::new(0, 0, 100, 100), true)]);
        let candidate = planner.candidate(1).unwrap();

        assert_eq!(candidate.slot, Slot::Primary);
        assert!(candidate.formats.contains(&Format::linear(b"XR24")));
    }

    #[test]
    fn small_window_is_an_overlay_candidate() {
        let planner = planner(&[layer(1, Rect::new(10, 10, 40, 40), true)]);
        assert_eq!(planner.candidate(1).unwrap().slot, Slot::Overlay(0));
    }

    #[test]
    fn shm_and_covered_layers_are_no_candidates() {
        let planner = planner(&[
            layer(1, Rect::new(10, 10, 40, 40), false),
            layer(2, Rect::new(0, 0, 50, 50), true),
            layer(3, Rect::new(5, 5, 20, 20), true),
        ]);
        assert!(planner.candidate(1).is_none());
        assert!(planner.candidate(2).is_none());
        assert!(planner.candidate(3).is_some());
    }

    #[test]
    fn rejected_formats_leave_the_candidate_set() {
        let mut planner = planner(&[layer(1, Rect::new(0, 0, 100, 100), true)]);
        planner.reject(Slot::Primary, Format::linear(b"XR24"));
        let candidate = planner.candidate(1).unwrap();
        assert!(!candidate.formats.contains(&Format::linear(b"XR24")));
    }

    #[test]
    fn translucent_layer_takes_a_blending_overlay_only() {
        let mut layer = layer(1, Rect::new(10, 10, 50, 50), true);
        layer.opaque = false;
        layer.format = Format::linear(b"AR24");
        let mut scratch = Vec::new();
        let bounds = Rect::new(0, 0, 100, 100);

        let flat: PlaneModel = "default".parse().unwrap();
        let plan = super::super::plan(&flat, bounds, &[Layer { ..layer }], None, &mut scratch);
        assert!(plan.overlays[0].is_none());

        let blending: PlaneModel = "default,blend".parse().unwrap();
        let plan = super::super::plan(&blending, bounds, &[layer], None, &mut scratch);
        assert_eq!(
            plan.overlays[0].is_some(),
            super::super::hardware_unverified()
                // opt-switch: owner=lead since=2026-12-17 hw-only
                && stilra_sys::opt!("overlay-translucent-blend")
        );
    }
}
