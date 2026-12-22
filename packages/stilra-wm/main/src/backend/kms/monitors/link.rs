//! A monitor whose link the driver lost: the next frame trains it with a new modeset.
use super::light::same_mode;
use crate::{
    backend::kms::{Options, Session, devices::Devices},
    state::State,
};
use std::cell::RefCell;
use stilra_sys::time::monotonic_ns;

/// The first pause between two trainings of a link that keeps failing.
const PAUSE_NS: u64 = 2_000_000_000;

/// How often a link was trained lately.
#[derive(Default)]
pub(in crate::backend::kms) struct Training {
    failures: u32,
    /// No training before this time.
    next: u64,
}

impl Training {
    /// The time to train again, or `None` to do it now. The pauses grow while the link
    /// keeps failing soon after them.
    fn put_off(&mut self, now: u64) -> Option<u64> {
        if now < self.next {
            return Some(self.next);
        }

        // It held for longer than the last pause.
        if now > self.next.saturating_add(PAUSE_NS << self.failures.min(5)) {
            self.failures = 0;
        }

        self.next = now.saturating_add(PAUSE_NS << self.failures.min(5));
        self.failures += 1;
        None
    }
}

impl Session<'_> {
    /// Has the next frame of `output` set its mode again, which trains the link. The driver
    /// takes modes off the list that the link cannot carry any more.
    pub(super) fn train_link(
        &mut self,
        output: u32,
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) {
        let now = monotonic_ns();
        let Some(head) = self.head_of_mut(output) else {
            return;
        };

        if let Some(at) = head.training.put_off(now) {
            let returns = self.monitors.returns.map_or(at, |returns| returns.min(at));
            self.monitors.returns = Some(returns);
            return;
        }

        let Some(head) = self.head_of(output) else {
            return;
        };
        let (name, running) = (head.plan.name.clone(), head.plan.mode);
        stilra_log::warn!("kms", output = name, "the link to the monitor is lost");

        let smaller = self.wanted_mode(head, options).and_then(|(modes, mode)| {
            let listed = modes.iter().any(|mode| same_mode(mode, &running));
            (!listed)
                .then(|| self.switch_mode((output, mode), devices, options, state))
                .transpose()
        });

        if let Err(error) = smaller {
            stilra_log::warn!("kms", output = name, "a mode for the link: {error}");
        }

        if let Some(head) = self.head_of_mut(output) {
            head.power.lost_link();
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_link_that_keeps_failing_is_trained_ever_less_often() {
    let mut training = Training::default();
    let mut now = 1_000 * PAUSE_NS;
    assert_eq!(
        training.put_off(now),
        None,
        "the first loss is trained at once"
    );
    assert_eq!(training.put_off(now + 1), Some(now + PAUSE_NS));

    for pause in [1, 2, 4, 8, 16, 32, 32] {
        let next = now + pause * PAUSE_NS;
        assert_eq!(training.put_off(next - 1), Some(next));
        assert_eq!(training.put_off(next), None);
        now = next;
    }

    // After a day without trouble it starts over.
    let next_day = now + 40_000 * PAUSE_NS;
    assert_eq!(training.put_off(next_day), None);
    assert_eq!(training.put_off(next_day + 1), Some(next_day + PAUSE_NS));
}
