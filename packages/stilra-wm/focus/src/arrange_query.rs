//! What arrangement reads and repaints around a layout pass: which windows each monitor
//! shows, the popup holding the keyboard and the surfaces of a raised window.
use wm_state::{ArrangeScratch, State};

pub trait ArrangeQueryState {
    fn prepare_arrange_scratch(&self, scratch: &mut ArrangeScratch);

    /// A newly focused float can rise without moving. Repaint its drawn
    /// surface group, including children and popups outside the window rect.
    fn damage_raised_window(&mut self, raised: Option<u32>);

    /// The topmost visible popup holding a grab.
    fn grabbed_popup(&self) -> Option<u32>;
}

impl ArrangeQueryState for State {
    #[inline]
    fn prepare_arrange_scratch(&self, scratch: &mut ArrangeScratch) {
        self.model
            .collect_arranged(&mut scratch.shown, &mut scratch.minimized);
        scratch.full_by_monitor.clear();
        for (monitor, output) in self.outputs.iter().enumerate() {
            let full = self
                .model
                .current_on(monitor)
                .filter(|&id| self.model.fullscreen(id))
                .map(|id| (id, output.canvas));
            scratch.full_by_monitor.push(full);
        }
    }

    #[inline]
    fn damage_raised_window(&mut self, raised: Option<u32>) {
        let Some(id) = raised else { return };

        for surface in &self.surfaces {
            if surface.order.root == Some(id)
                && let Some(rect) = surface.rect
            {
                self.dirty.add(rect);
            }
        }
    }

    #[inline]
    fn grabbed_popup(&self) -> Option<u32> {
        self.surfaces
            .iter()
            .rev()
            .find(|s| {
                s.rect.is_some()
                    && s.popups
                        .xdg
                        .as_ref()
                        .is_some_and(|p| p.grabbed && !p.dismissed)
            })
            .map(|s| s.id)
    }
}
