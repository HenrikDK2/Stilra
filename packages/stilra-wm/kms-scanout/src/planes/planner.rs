//! Stateful per-frame plane planner with bounded, surface-scoped refusal isolation.
use super::{Cursor, Format, Layer, Plan, PlaneModel, Slot, plan};
use wm_core_api::layout::Rect;

/// Maximum per-surface refusal records kept in memory at once.
pub const MAX_SCOPED_REJECTS: usize = 64;

pub struct Planner {
    pub(super) model: PlaneModel,
    /// Per-frame scratch, kept so planning does not allocate.
    pub(super) layers: Vec<Layer>,
    composed_above: Vec<Rect>,
    /// Output bounds of the last plan.
    pub(super) bounds: Rect,
    current: Option<Plan>,
    /// `Cursor::generation` the plan was made for: a bigger image leaves the plane.
    cursor_generation: u64,
    cursor_rect: Rect,
    /// Cursor `(generation, rect)` for which the cursor plane was refused.
    cursor_refused_for: Option<(u64, Rect)>,
}

impl Planner {
    pub fn new(model: PlaneModel) -> Box<Self> {
        Box::new(Self {
            model,
            layers: Vec::new(),
            composed_above: Vec::new(),
            bounds: Rect::new(0, 0, 0, 0),
            current: None,
            cursor_generation: 0,
            cursor_rect: Rect::default(),
            cursor_refused_for: None,
        })
    }

    /// Whether the cursor image changed since the last plan; a size change can move the
    /// cursor between its plane and composition.
    #[inline]
    pub fn cursor_changed(&self, generation: u64) -> bool {
        self.cursor_generation != generation
    }

    #[inline]
    pub fn software_cursor_moved(&self, rect: Rect) -> bool {
        self.current
            .is_some_and(|plan| plan.cursor == super::CursorPath::Compose)
            && self.cursor_rect != rect
    }

    /// Size of the cursor plane's buffers; `None` without a cursor plane.
    #[inline]
    pub fn cursor_buffer_size(&self) -> Option<(i32, i32)> {
        self.model.cursor.as_ref().map(|caps| caps.max_size)
    }

    /// The plan traced last, if the planner ran.
    #[inline]
    pub fn current(&self) -> Option<Plan> {
        self.current
    }

    /// Drops the last plan so composition does not skip overlays after a fallback frame.
    #[inline]
    pub fn clear_current(&mut self) {
        self.current = None;
    }

    /// Whether the cursor plane is currently refused for the active cursor state.
    #[inline]
    pub fn cursor_refused(&self) -> bool {
        self.model.cursor_refused_frame
    }

    /// Whether the cursor plane is refused for `(generation, rect)` without mutating state.
    #[inline]
    pub fn cursor_refused_for(&self, generation: u64, rect: Rect) -> bool {
        self.model.cursor_refused_frame && self.cursor_refused_for == Some((generation, rect))
    }

    /// The layer of surface `id` in the last plan.
    #[inline]
    pub fn layer(&self, id: u32) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    /// Never plan `format` on plane `slot` again; the next frame replans.
    pub fn reject(&mut self, slot: Slot, format: Format) {
        if !self.model.rejected.contains(&(slot, format)) {
            self.model.rejected.push((slot, format));
        }
    }

    /// Refuse `(slot, format)` for `surface` only, leaving other surfaces unaffected.
    #[inline]
    pub fn reject_surface(&mut self, slot: Slot, surface: u32, format: Format) {
        let entry = (slot, surface, format);
        if self.model.rejected_surfaces.contains(&entry) {
            return;
        }
        if self.model.rejected_surfaces.len() >= MAX_SCOPED_REJECTS {
            self.model.rejected_surfaces.remove(0);
        }
        self.model.rejected_surfaces.push(entry);
    }

    /// Clears scoped refusals for `surface` after it attaches a new buffer.
    #[inline]
    pub fn clear_surface_rejections(&mut self, surface: u32) {
        self.model
            .rejected_surfaces
            .retain(|&(_, id, _)| id != surface);
    }

    /// Clears all scoped surface and cursor refusals (e.g. on modeset).
    pub fn clear_all_surface_rejections(&mut self) {
        self.model.rejected_surfaces.clear();
        self.model.cursor_refused_frame = false;
        self.cursor_refused_for = None;
    }

    /// Retains a cursor plane refusal until cursor image, position, or modeset changes.
    #[inline]
    pub fn refuse_cursor(&mut self, generation: u64, rect: Rect) {
        self.cursor_refused_for = Some((generation, rect));
        self.model.cursor_refused_frame = true;
    }

    /// Clears a prior cursor plane refusal once the cursor image or position changes,
    /// returning whether the cursor plane remains refused.
    #[inline]
    pub fn sync_cursor_refusal(&mut self, generation: u64, rect: Rect) -> bool {
        if self
            .cursor_refused_for
            .is_some_and(|refused| refused != (generation, rect))
        {
            self.cursor_refused_for = None;
            self.model.cursor_refused_frame = false;
        }
        self.model.cursor_refused_frame
    }

    /// Starts a frame: the emptied layer list the caller fills bottom to top.
    #[inline]
    pub fn begin(&mut self) -> &mut Vec<Layer> {
        self.layers.clear();
        &mut self.layers
    }

    /// Plans the layers of [`Self::begin`] with the pointer `cursor` of image `generation`
    /// on an output of `bounds`. Returns the plan when it differs from the last one.
    pub fn finish(&mut self, bounds: Rect, cursor: Cursor, generation: u64) -> Option<Plan> {
        if !self.model.rejected_surfaces.is_empty() {
            let layers = &self.layers;
            self.model
                .rejected_surfaces
                .retain(|&(_, id, _)| layers.iter().any(|layer| layer.id == id));
        }

        let next = plan(
            &self.model,
            bounds,
            &self.layers,
            Some(cursor),
            &mut self.composed_above,
        );
        self.cursor_generation = generation;
        self.cursor_rect = cursor.rect;
        self.bounds = bounds;

        if self.current == Some(next) {
            return None;
        }

        self.current = Some(next);

        Some(next)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use crate::planes::{CursorPath, Primary};

    fn layer(id: u32, rect: Rect) -> Layer {
        Layer {
            yuv: None,
            id,
            rect,
            source: (rect.w, rect.h),
            format: Format::linear(b"XR24"),
            opaque: true,
            plain: true,
            dmabuf: true,
        }
    }

    fn cursor() -> Cursor {
        Cursor {
            rect: Rect::new(0, 0, 8, 8),
            format: Format::linear(b"AR24"),
        }
    }

    #[test]
    fn surface_scoped_refusal_does_not_poison_other_surfaces_on_same_format() {
        let bounds = Rect::new(0, 0, 100, 100);
        let format = Format::linear(b"XR24");
        let mut planner = Planner::new("default".parse().unwrap());

        planner.begin().push(layer(1, bounds));
        let first = planner.finish(bounds, cursor(), 0).unwrap();
        assert_eq!(first.primary, Primary::Scanout(1));

        // Refuse surface 1 on primary XR24: surface 1 must fall back to Compose.
        planner.reject_surface(Slot::Primary, 1, format);
        planner.begin().push(layer(1, bounds));
        let fallback = planner.finish(bounds, cursor(), 0).unwrap();
        assert_eq!(fallback.primary, Primary::Compose);

        // Surface 2 with the exact same XR24 format MUST still scan out directly.
        planner.begin().push(layer(2, bounds));
        let good = planner.finish(bounds, cursor(), 0).unwrap();
        assert_eq!(good.primary, Primary::Scanout(2));

        // Surface 1 attaching a new buffer clears its refusal.
        planner.reject_surface(Slot::Primary, 1, format);
        planner.clear_surface_rejections(1);
        planner.begin().push(layer(1, bounds));
        let recovered = planner.finish(bounds, cursor(), 0).unwrap();
        assert_eq!(recovered.primary, Primary::Scanout(1));
    }

    #[test]
    fn cursor_refusal_persists_until_cursor_changes_and_scoped_rejections_are_capped() {
        let bounds = Rect::new(0, 0, 100, 100);
        let format = Format::linear(b"XR24");
        let mut planner = Planner::new("default".parse().unwrap());
        let rect = Rect::new(10, 10, 8, 8);

        planner.refuse_cursor(1, rect);
        assert!(planner.sync_cursor_refusal(1, rect));
        assert!(planner.cursor_refused());
        assert!(planner.cursor_refused_for(1, rect));
        planner.begin();
        let composed = planner.finish(bounds, cursor(), 1).unwrap();
        assert_eq!(composed.cursor, CursorPath::Compose);

        // Moving the cursor or changing its image clears the refusal.
        assert!(!planner.cursor_refused_for(1, Rect::new(12, 10, 8, 8)));
        assert!(!planner.sync_cursor_refusal(1, Rect::new(12, 10, 8, 8)));
        assert!(!planner.cursor_refused());
        planner.begin();
        let restored = planner.finish(bounds, cursor(), 1).unwrap();
        assert_eq!(restored.cursor, CursorPath::Plane);

        for id in 0..=(MAX_SCOPED_REJECTS as u32 + 5) {
            planner.reject_surface(Slot::Overlay(0), id, format);
        }
        assert_eq!(planner.model.rejected_surfaces.len(), MAX_SCOPED_REJECTS);
    }
}
