//! Blanked outputs show black: once that frame is composed, damage under them is dropped
//! so client commits do not compose and flip a screen nobody sees. The KMS backend then
//! powers the display down (`backend/kms/power.rs`); a capture keeps it composing black.

use crate::state::State;
use wm_core::layout::Rect;

impl State {
    /// Forgets that `id` shows black: it was unblanked or blanked again.
    pub(super) fn blank_unshown(&mut self, id: u32) {
        self.idle.blank_shown.retain(|shown| *shown != id);
    }

    /// `id` composed its black frame and nothing needs it composed: its display may sleep.
    pub(crate) fn output_may_sleep(&self, id: u32) -> bool {
        self.idle.blank_shown.contains(&id)
    }

    /// Drops damage inside outputs that already presented their black frame. Called before
    /// each draw decision. A capture that copies composed frames keeps full composition.
    pub(crate) fn discard_blanked_damage(&mut self) {
        let idle = &mut self.idle;
        idle.blank_shown.retain(|id| idle.outputs_off.contains(id));

        if idle.outputs_off.is_empty() {
            return;
        }

        if self.capture.needs_composition() {
            idle.blank_shown.clear();
            return;
        }

        for index in 0..self.outputs.len() {
            let (id, canvas) = (self.outputs[index].id, self.outputs[index].canvas);

            // The black frame is pending while damage still covers the whole canvas.
            if self.idle.outputs_off.contains(&id)
                && !self.idle.blank_shown.contains(&id)
                && !covered(&self.dirty, canvas)
            {
                self.idle.blank_shown.push(id);
            }
        }

        if self.idle.blank_shown.is_empty() || self.dirty.is_empty() {
            return;
        }

        let cuts: Vec<Rect> = self
            .outputs
            .iter()
            .filter(|output| self.idle.blank_shown.contains(&output.id))
            .map(|output| output.canvas)
            .collect();
        let before: Vec<Rect> = self.dirty.iter().collect();
        self.dirty.clear();

        for rect in before {
            let mut pieces = vec![rect];

            for cut in &cuts {
                pieces = pieces
                    .into_iter()
                    .flat_map(|piece| piece.subtract(*cut))
                    .collect();
            }

            for piece in pieces {
                self.dirty.add(piece);
            }
        }
    }
}

fn covered(dirty: &wm_core::damage::Damage, canvas: Rect) -> bool {
    dirty.iter().any(|rect| rect.clip(canvas) == canvas)
}

#[cfg(test)]
#[path = "blank_tests.rs"]
mod tests;
