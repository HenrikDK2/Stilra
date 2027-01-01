//! Callback coverage in paint order, sharing stack and rectangle scratch across targets.

use super::{Rect, State, Surface};
use crate::render::hdr_surface::shown::HdrShownState;
use crate::{render::fill::FillState as _, state::access::AccessState as _};

/// Frame callbacks occlusion behaviour of the compositor.
pub(crate) trait FrameCallbacksOcclusionState {
    fn occluded_where<'a>(
        &'a self,
        filter: impl Fn(&&Surface) -> bool + Clone + 'a,
    ) -> impl Iterator<Item = u32> + 'a;
    fn occluded_on(&self, target: &Surface, area: Rect) -> bool;
    fn occluded<'a>(
        &self,
        target: &Surface,
        stack: impl Iterator<Item = &'a Surface>,
        open: &mut Vec<Rect>,
        next: &mut Vec<Rect>,
        bounds: Rect,
    ) -> bool;
}

impl FrameCallbacksOcclusionState for State {
    fn occluded_where<'a>(
        &'a self,
        filter: impl Fn(&&Surface) -> bool + Clone + 'a,
    ) -> impl Iterator<Item = u32> + 'a {
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds: self.bounds(),
            background: self.desktop_pixel(),
        };

        let mut targets = self.surfaces.iter().filter(filter.clone());
        // Streaming avoids building a stack for one callback, or when a blanked
        // output can cover an entire image before we even look at the stack.
        let stack = (self.session.idle.outputs_off.is_empty() && targets.clone().nth(1).is_some())
            .then(|| {
                scene
                    .ordered()
                    .filter(|s| s.rect.is_some())
                    .collect::<Vec<_>>()
            });

        let mut open = Vec::new();
        let mut next = Vec::new();
        let mut index = 0;
        std::iter::from_fn(move || {
            loop {
                let (surface, covered) = if let Some(ordered) = &stack {
                    let surface = *ordered.get(index)?;
                    let start = index;
                    index += 1;

                    if !filter(&surface) {
                        continue;
                    }

                    // Starting at this target avoids searching the same stack prefix
                    // again for every waiter. Only surfaces above it can cover it.
                    let above = ordered[start..].iter().copied();
                    (
                        surface,
                        self.occluded(surface, above, &mut open, &mut next, self.bounds()),
                    )
                } else {
                    let surface = targets.next()?;
                    (
                        surface,
                        self.occluded(
                            surface,
                            scene.ordered(),
                            &mut open,
                            &mut next,
                            self.bounds(),
                        ),
                    )
                };

                if covered {
                    return Some(surface.id);
                }
            }
        })
    }

    fn occluded_on(&self, target: &Surface, area: Rect) -> bool {
        if self.render.anim.moving() || self.render.anim.active() {
            return false;
        }
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds: self.bounds(),
            background: self.desktop_pixel(),
        };
        self.occluded(
            target,
            scene.ordered(),
            &mut Vec::new(),
            &mut Vec::new(),
            area,
        )
    }

    fn occluded<'a>(
        &self,
        target: &Surface,
        stack: impl Iterator<Item = &'a Surface>,
        open: &mut Vec<Rect>,
        next: &mut Vec<Rect>,
        bounds: Rect,
    ) -> bool {
        if target.visual.is_some()
            || self.capture.watches_surface(target.id)
            || self.capture.exclude.hides(target.id)
            || self.overlay_shows(target.id)
        {
            return false;
        }

        let image = target.buffer_rect().clip(target.content());
        let image = image.clip(bounds);

        if image.w <= 0 || image.h <= 0 {
            return false;
        }

        // A blanked output covers its part of the image like an opaque window.
        let blanked = self
            .outputs
            .iter()
            .filter(|output| self.session.idle.outputs_off.contains(&output.id))
            .map(|output| output.canvas.clip(image))
            .filter(|area| !area.is_empty());
        let above = stack
            .skip_while(|surface| surface.id != target.id)
            .skip(1)
            // Both the content and the opaque border lie inside the tile.
            .filter(|surface| {
                surface
                    .rect
                    .is_some_and(|tile| !tile.clip(image).is_empty())
            })
            .filter_map(|surface| {
                crate::render::visibility::occluder(
                    self,
                    surface,
                    image,
                    self.render.effects_enabled,
                )
            });

        // Allocate only for partial coverage. Reuse the fragments across targets.
        open.clear();

        for cover in blanked.chain(above) {
            if cover == image {
                return true;
            }

            if open.is_empty() {
                open.push(image);
            }

            next.clear();

            for piece in open.iter() {
                next.extend(piece.subtract(cover));
            }

            std::mem::swap(open, next);

            if open.is_empty() {
                return true;
            }
        }

        false
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
