//! A GPU frame already in flight at map time may not have a sequence yet.
//! Latch the first composition. Repainting a rejected modeset with a
//! software cursor reuses its sequence, while a new modeset can skip it.
use super::{Animations, Clock};

#[derive(Clone, Copy)]
pub(super) enum Start {
    OnComposition,
    OnFlip(u64),
    Running,
}

impl Start {
    pub(super) fn for_output(presentation_clock: bool) -> Self {
        if presentation_clock {
            Self::OnComposition
        } else {
            Self::Running
        }
    }

    pub(super) fn waiting(self) -> bool {
        !matches!(self, Self::Running)
    }
}

impl Animations {
    fn session_clocks(&mut self) -> impl Iterator<Item = (&mut Start, &mut Clock)> {
        self.session
            .iter_mut()
            .map(|run| (&mut run.start, &mut run.clock))
            .chain(
                self.panel_fades
                    .iter_mut()
                    .map(|fade| (&mut fade.start, &mut fade.clock)),
            )
    }

    pub(crate) fn session_composing(&mut self, sequence: u64) {
        for (start, _) in self.session_clocks() {
            if matches!(start, Start::OnComposition) {
                *start = Start::OnFlip(sequence);
            }
        }
    }

    pub(crate) fn session_presented(&mut self, sequence: u64) {
        let mut now = None;
        for (start, clock) in self.session_clocks() {
            if matches!(*start, Start::OnFlip(frame) if sequence >= frame) {
                *start = Start::Running;
                clock.start = *now.get_or_insert_with(stilra_sys::time::monotonic_ns);
            }
        }
    }
}
