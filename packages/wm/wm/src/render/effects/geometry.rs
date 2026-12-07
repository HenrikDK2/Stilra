use super::{Scene, blur::Grid};
use crate::{
    render::{Damage, animated::Placement},
    state::Surface,
};

use wm_core::{config::Effects, layout::Rect};

#[derive(PartialEq, Eq, Clone, Copy)]
struct Geometry {
    id: u32,
    tile: Rect,
    buffer: Rect,
    border: bool,
    opaque: bool,
    animation_opacity: u8,
    effects: Effects,
}

impl Geometry {
    fn new(s: &Surface, mode: GeometryMode) -> Option<Self> {
        // Vulkan samples animated placements. Software backdrop sampling uses
        // layout geometry, even while the output paints animated windows.
        let (tile, buffer, animation_opacity) = match (mode, s.visual) {
            (GeometryMode::Animated, Some(visual)) => {
                let placement = Placement::of(s)?;
                (placement.tile, placement.image, visual.opacity)
            }
            _ => (s.rect?, s.buffer_rect(), 100),
        };

        Some(Self {
            id: s.id,
            tile,
            buffer,
            border: s.border,
            opaque: s.force_opaque,
            animation_opacity,
            effects: s.effects,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum GeometryMode {
    Layout,
    Animated,
}

#[derive(Default)]
pub struct History {
    old: Vec<Geometry>,
    next: Vec<Geometry>,
}

impl History {
    pub fn update(
        &mut self,
        scene: Scene,
        mode: GeometryMode,
        dirty: &mut Damage,
        mut invalidate: impl FnMut(u32, Rect, &mut Damage),
    ) {
        self.next.clear();
        self.next
            .extend(scene.ordered().filter_map(|s| Geometry::new(s, mode)));

        if self.old == self.next {
            return;
        }

        for (stack, other) in [(&self.old, &self.next), (&self.next, &self.old)] {
            for (i, s) in stack.iter().enumerate() {
                if other.get(i) == Some(s) {
                    continue;
                }

                let area = s.tile;
                invalidate(s.id, area, dirty);

                for above in &stack[i + 1..] {
                    if above.effects.blur == 0 {
                        continue;
                    }

                    let pad = Grid::new(above.effects.blur).halo();
                    let expanded = Rect::new(
                        area.x.saturating_sub(pad),
                        area.y.saturating_sub(pad),
                        area.w.saturating_add(2 * pad),
                        area.h.saturating_add(2 * pad),
                    );
                    dirty.add(expanded.clip(above.tile));
                }
            }
        }

        std::mem::swap(&mut self.old, &mut self.next);
    }
}
