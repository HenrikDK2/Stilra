//! Where the parts of a scene are painted.

use super::*;

pub(super) trait SceneSink {
    fn background(&mut self, piece: Rect, color: [f32; 4]) -> Result<()>;
    fn preview(
        &mut self,
        zone: crate::animation::Zone,
        colors: crate::render::tile_preview::Colors,
        damage: Rect,
    ) -> Result<()>;
    fn surface(
        &mut self,
        state: &State,
        target: draw::Placed<'_>,
        piece: Rect,
        backdrops: Option<&Backdrops>,
    ) -> Result<()>;
    fn ghost(&mut self, ghost: &crate::animation::Ghost, damage: Rect) -> Result<()>;
    fn overlays(&mut self, state: &State, damage: Rect, show_banner: bool) -> Result<bool>;
    fn gpu_boundary(&mut self, stage: &'static str, surface: u32);
}

impl SceneSink for Paint<'_> {
    fn background(&mut self, piece: Rect, color: [f32; 4]) -> Result<()> {
        let color = match self.hdr_scene_params() {
            Some(params) => params.sdr_rgba_to_hdr(color),
            None => color,
        };
        self.overwrite(area(piece), color)
    }

    fn preview(
        &mut self,
        zone: crate::animation::Zone,
        colors: crate::render::tile_preview::Colors,
        damage: Rect,
    ) -> Result<()> {
        paint_zone::<std::io::Error>(zone, colors, damage, |piece, color| {
            if visible(piece) {
                self.fill_sdr(area(piece), premultiplied(color))?;
            }
            Ok(())
        })
    }

    fn surface(
        &mut self,
        state: &State,
        target: draw::Placed<'_>,
        piece: Rect,
        backdrops: Option<&Backdrops>,
    ) -> Result<()> {
        draw::draw(state, self, target, piece, backdrops, true)
    }

    fn ghost(&mut self, ghost: &crate::animation::Ghost, damage: Rect) -> Result<()> {
        ghost::draw_ghost(self, ghost, damage)
    }

    fn overlays(&mut self, state: &State, damage: Rect, show_banner: bool) -> Result<bool> {
        draw::paint_overlays(state, self, damage, show_banner)
    }

    fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        Paint::gpu_boundary(self, stage, surface);
    }
}
