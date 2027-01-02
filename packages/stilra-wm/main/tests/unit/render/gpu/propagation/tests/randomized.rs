use super::equivalence::{Pair, resize};
use super::*;
use wm_view_model::animation_path::Visual;

struct Random(u64);

impl Random {
    fn next(&mut self, bound: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 32) as u32) % bound
    }

    fn rect(&mut self) -> Rect {
        Rect::new(
            self.next(128) as i32 - 24,
            self.next(128) as i32 - 24,
            self.next(80) as i32 + 1,
            self.next(80) as i32 + 1,
        )
    }
}

fn configure(state: &mut State, random: &mut Random) {
    for surface in &mut state.surfaces[1..] {
        let tile = random.rect();
        let tile = Rect::new(tile.x, tile.y, tile.w.max(12), tile.h.max(12));
        surface.rect = Some(tile);
        surface.image.w = tile.w + random.next(9) as i32 - 4;
        surface.image.h = tile.h + random.next(9) as i32 - 4;
        surface.image.alpha = random.next(4) != 0;
        surface.material.effects.blur = random.next(32) as u16;
        surface.material.effects.frost = random.next(101) as u8;
        surface.material.effects.opacity = if random.next(2) == 0 { 100 } else { 75 };
        surface.material.force_opaque = random.next(7) == 0;
        surface.decoration.border = random.next(2) != 0;
        surface.decoration.border_color = [40, 60, 80, if random.next(2) == 0 { 255 } else { 128 }];
        if random.next(3) == 0 {
            let mut region = wm_scene::effects::Region::default();
            region.add(Rect::new(1, 1, tile.w.max(8) / 2, tile.h.max(8) / 2));
            surface
                .material
                .blur
                .apply(&region, wm_output::scale::Scale::ONE);
            surface.material.blur.set_limited(true);
        }
        if random.next(4) == 0 {
            surface.visual = Some(Visual {
                base: tile,
                tile: random.rect(),
                opacity: 90,
                clip: None,
                stretch: true,
            });
        }
    }
}

#[stilra_unit::test]
fn varied_stacks_preserve_exact_dirty_and_stale_rectangles() {
    for seed in 1..=96 {
        with_scene(6, |state| {
            resize(state, 128);
            let mut random = Random(seed);
            configure(state, &mut random);
            let mut pair = Pair::new(state);
            for frame in 0..4 {
                pair.reset(state);
                if frame == 1 {
                    state.surfaces.swap(1, 2);
                } else if frame == 2 {
                    state.surfaces[1].rect = Some(random.rect());
                } else if frame == 3 {
                    state.surfaces[2].material.effects.opacity = 60;
                }
                for _ in 0..12 {
                    let index = random.next(state.surfaces.len() as u32) as usize;
                    let rect = random.rect();
                    pair.commit(state, index, rect);
                    if random.next(2) == 0 {
                        pair.commit(state, index, rect);
                    }
                }
                state.dirty.add(random.rect());
                pair.compare(state);
            }
        });
    }
}
