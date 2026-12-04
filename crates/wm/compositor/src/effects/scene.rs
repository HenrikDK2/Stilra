use crate::state::Surface;
use wm_core::{focus::Desktop, layout::Rect};

#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub surfaces: &'a [Surface],
    pub model: &'a Desktop,
    pub bounds: Rect,
}

impl<'a> Scene<'a> {
    pub fn layer(self, layer: i8) -> impl Iterator<Item = &'a Surface> {
        let windows = self
            .surfaces
            .iter()
            .filter(move |s| s.stack == layer && s.stack_root.is_none());
        let floats = self
            .model
            .stack()
            .take_while(move |_| layer == 0)
            .flat_map(move |id| {
                self.surfaces
                    .iter()
                    .filter(move |s| s.stack_root == Some(id))
            });
        windows.chain(floats)
    }

    pub fn ordered(self) -> impl Iterator<Item = &'a Surface> {
        (-2..=2).flat_map(move |layer| self.layer(layer))
    }
}
