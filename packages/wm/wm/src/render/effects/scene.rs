use crate::state::Surface;
use wm_core::{focus::Desktop, layout::Rect};

#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub surfaces: &'a [Surface],
    pub model: &'a Desktop,
    pub bounds: Rect,
    pub background: [u8; 4],
    pub pixel_pool: Option<&'a stilra_sys::pool::Pool>,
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

impl<'a> Scene<'a> {
    pub(super) fn backdrop(
        self,
        target: &Surface,
        input: wm_core::layout::Rect,
    ) -> (u64, Option<&'a Surface>) {
        let mut signature = 0u64;
        let mut count = 0;
        let mut sole = None;

        for p in self.ordered().take_while(|p| p.id != target.id) {
            let Some(r) = p.rect else { continue };
            count += 1;

            if !super::cache::overlaps(r, input) {
                continue;
            }

            if p.effects.blur != 0 || p.effects.frost != 0 {
                sole = Some(p);
            }

            let b = p.buffer_rect();

            for n in [
                p.id,
                r.x as u32,
                r.y as u32,
                r.w as u32,
                r.h as u32,
                b.x as u32,
                b.y as u32,
                b.w as u32,
                b.h as u32,
                p.border as u32,
                p.force_opaque as u32,
                p.effects.opacity as u32,
                p.alpha_modifier.current(),
                p.effects.blur as u32,
                p.effects.frost as u32,
                p.blur.serial,
            ] {
                signature = (signature ^ u64::from(n)).wrapping_mul(1099511628211);
            }
        }

        // A sole lower window has no indirect surface dependencies.
        (signature, if count == 1 { sole } else { None })
    }
}
