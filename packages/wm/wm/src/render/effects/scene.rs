use crate::state::Surface;
use wm_core::{focus::Desktop, layout::Rect};

#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub surfaces: &'a [Surface],
    pub model: &'a Desktop,
    pub bounds: Rect,
    pub background: [u8; 4],
}

impl<'a> Scene<'a> {
    pub fn layer(self, layer: i8) -> impl Iterator<Item = &'a Surface> {
        self.paint_stage(layer, false)
    }

    /// With a preview, split the normal window layer at the floating stack.
    pub(crate) fn paint_stage(self, layer: i8, split: bool) -> impl Iterator<Item = &'a Surface> {
        let windows = self
            .surfaces
            .iter()
            .take(if split && layer == 1 {
                0
            } else {
                self.surfaces.len()
            })
            .filter(move |s| {
                s.stack == if split && layer > 1 { layer - 1 } else { layer }
                    && s.stack_root.is_none()
                    && s.lift == 0
            });
        let floats = self
            .model
            .stack()
            .take_while(move |_| layer == i8::from(split))
            .flat_map(move |id| {
                self.surfaces
                    .iter()
                    .filter(move |s| s.stack_root == Some(id) && s.lift == 0)
            });
        // Peeked windows (dock previews) draw above every window, lowest rank first.
        let lifted = (1..=crate::animation::LIFT_MAX)
            .take_while(move |_| layer == i8::from(split))
            .flat_map(move |rank| self.surfaces.iter().filter(move |s| s.lift == rank));

        windows.chain(floats).chain(lifted)
    }

    pub fn ordered(self) -> impl Iterator<Item = &'a Surface> {
        (-2..=3).flat_map(move |layer| self.layer(layer))
    }
}
