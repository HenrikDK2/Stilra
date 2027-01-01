//! Blanked outputs show black: once that frame is composed, damage under them is dropped
//! so client commits do not compose and flip a screen nobody sees. The KMS backend then
//! powers the display down (`backend/kms/power.rs`); a capture keeps it composing black.

use crate::state::State;
use wm_core::layout::Rect;

/// Idle blank behaviour of the compositor.
pub(crate) trait IdleBlankState {
    /// Forgets that `id` shows black: it was unblanked or blanked again.
    fn blank_unshown(&mut self, id: u32);
    /// `id`'s black frame was presented and nothing needs it composed: its display may
    /// sleep, and nothing of the desktop can still be on it.
    fn output_may_sleep(&self, id: u32) -> bool;
    /// The frame about to be composed is `seq + 1`: for blanked outputs it is their black
    /// frame when damage still covers the whole canvas.
    fn note_black_composing(&mut self);
    /// The display presented frame `sequence`: black frames up to it are on screen.
    fn black_frame_shown(&mut self, sequence: u64);
    /// Drops damage inside outputs that already presented their black frame. Called before
    /// each draw decision. A capture that copies composed frames keeps full composition.
    fn discard_blanked_damage(&mut self);
}

impl IdleBlankState for State {
    fn blank_unshown(&mut self, id: u32) {
        self.session.idle.blank_shown.retain(|shown| *shown != id);
        self.session
            .idle
            .blank_frame
            .retain(|(held, _)| *held != id);
        self.session
            .idle
            .blank_presented
            .retain(|shown| *shown != id);
    }

    #[inline]
    fn output_may_sleep(&self, id: u32) -> bool {
        self.session.idle.blank_presented.contains(&id)
    }

    fn note_black_composing(&mut self) {
        let frame = self.clock.seq.wrapping_add(1);

        for output in &self.outputs {
            let id = output.id;

            if self.views.draws(id)
                && self.session.idle.outputs_off.contains(&id)
                && !self.session.idle.blank_presented.contains(&id)
                && !self
                    .session
                    .idle
                    .blank_frame
                    .iter()
                    .any(|(held, _)| *held == id)
                && covered(&self.dirty, output.canvas)
            {
                self.session.idle.blank_frame.push((id, frame));
            }
        }
    }

    fn black_frame_shown(&mut self, sequence: u64) {
        let views = &self.views;
        let idle = &mut self.session.idle;
        let (done, waiting): (Vec<_>, Vec<_>) = idle
            .blank_frame
            .drain(..)
            .partition(|(id, frame)| *frame <= sequence && views.draws(*id));
        idle.blank_frame = waiting;
        idle.blank_presented
            .extend(done.into_iter().map(|(id, _)| id));
    }

    fn discard_blanked_damage(&mut self) {
        let idle = &mut self.session.idle;
        idle.blank_shown.retain(|id| idle.outputs_off.contains(id));
        idle.blank_frame
            .retain(|(id, _)| idle.outputs_off.contains(id));
        idle.blank_presented
            .retain(|id| idle.outputs_off.contains(id));

        if idle.outputs_off.is_empty() {
            idle.blank_interrupted.clear();
            return;
        }

        if self.capture.needs_composition() {
            idle.blank_shown.clear();
            idle.blank_frame.clear();
            idle.blank_presented.clear();
            idle.blank_interrupted.clone_from(&idle.outputs_off);
            return;
        }

        for id in std::mem::take(&mut idle.blank_interrupted) {
            if idle.outputs_off.contains(&id)
                && let Some(output) = self.outputs.iter().find(|output| output.id == id)
            {
                self.dirty.add(output.canvas);
            }
        }

        for index in 0..self.outputs.len() {
            let (id, canvas) = (self.outputs[index].id, self.outputs[index].canvas);

            // The black frame is pending while damage still covers the whole canvas.
            if self.session.idle.outputs_off.contains(&id)
                && !self.session.idle.blank_shown.contains(&id)
                && !covered(&self.dirty, canvas)
            {
                self.session.idle.blank_shown.push(id);
            }
        }

        if self.session.idle.blank_shown.is_empty() || self.dirty.is_empty() {
            return;
        }

        let cuts: Vec<Rect> = self
            .outputs
            .iter()
            .filter(|output| self.session.idle.blank_shown.contains(&output.id))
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

#[cfg(feature = "unit-tests")]
mod tests;
