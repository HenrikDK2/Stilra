use wm_core::{focus::Desktop, layout::Rect};

/// Owners drawn lifted at once (the hovered window and those still fading
/// out) and the highest peek rank: lifted windows draw above every window.
pub const LIFT_MAX: u8 = 4;

/// Where a surface sits in the paint order. Implemented by the root's
/// surface type; the getters are plain field reads, inlined into the
/// per-surface loops.
pub trait Stacked {
    /// Stacking layer: background -2, bottom -1, windows 0, top 1, overlay 2.
    fn stack(&self) -> i8;
    /// The floating window this surface belongs to, if it floats.
    fn stack_root(&self) -> Option<u32>;
    /// Peek rank, 0 when not lifted.
    fn lift(&self) -> u8;
}

pub struct Scene<'a, S> {
    pub surfaces: &'a [S],
    pub model: &'a Desktop,
    pub bounds: Rect,
    pub background: [u8; 4],
}

impl<S> Clone for Scene<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for Scene<'_, S> {}

impl<'a, S: Stacked> Scene<'a, S> {
    pub fn layer(self, layer: i8) -> impl Iterator<Item = &'a S> {
        self.paint_stage(layer, false)
    }

    /// With a preview, split the normal window layer at the floating stack.
    pub fn paint_stage(self, layer: i8, split: bool) -> impl Iterator<Item = &'a S> {
        let windows = self
            .surfaces
            .iter()
            .take(if split && layer == 1 {
                0
            } else {
                self.surfaces.len()
            })
            .filter(move |s| {
                s.stack() == if split && layer > 1 { layer - 1 } else { layer }
                    && s.stack_root().is_none()
                    && s.lift() == 0
            });

        // Only the window stage traverses floating windows and lifted surfaces.
        let stack = (layer == i8::from(split)).then_some(self);
        let floats = stack
            .into_iter()
            .flat_map(|scene| scene.model.stack())
            .flat_map(move |id| {
                self.surfaces
                    .iter()
                    .filter(move |s| s.stack_root() == Some(id) && s.lift() == 0)
            });

        // Peeked windows (dock previews) draw above every window, lowest rank first.
        let lifted = stack
            .into_iter()
            .flat_map(|scene| {
                let high = scene.surfaces.iter().map(|s| s.lift()).max().unwrap_or(0);
                1..=high.min(LIFT_MAX)
            })
            .flat_map(move |rank| self.surfaces.iter().filter(move |s| s.lift() == rank));

        windows.chain(floats).chain(lifted)
    }

    pub fn ordered(self) -> impl Iterator<Item = &'a S> {
        (-2..=3).flat_map(move |layer| self.layer(layer))
    }
}
