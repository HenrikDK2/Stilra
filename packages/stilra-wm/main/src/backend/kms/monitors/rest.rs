//! Pauses between tries of what keeps failing, and the monitors that rest for that reason.

/// The first pause.
const PAUSE_NS: u64 = 2_000_000_000;

/// The pause doubles this often.
const DOUBLINGS: u32 = 5;

/// Grows the pause while something fails again soon after the last one. That a try started
/// well says nothing: a driver can pass the test and refuse the first picture.
#[derive(Default)]
pub(in crate::backend::kms) struct Pauses {
    failures: u32,
    /// No try before this time.
    next: u64,
}

impl Pauses {
    fn length(&self) -> u64 {
        PAUSE_NS << self.failures.min(DOUBLINGS)
    }

    /// It failed, the next try comes later. Returns whether it had worked for a while.
    pub(super) fn failed(&mut self, now: u64) -> bool {
        let worked = self.failures == 0 || now > self.next.saturating_add(self.length());

        if worked {
            self.failures = 0;
        }

        self.next = now.saturating_add(self.length());
        self.failures += 1;
        worked
    }

    /// The end of the pause, if one lasts.
    pub(super) fn until(&self, now: u64) -> Option<u64> {
        (now < self.next).then_some(self.next)
    }
}

struct Rest {
    /// The connector.
    name: String,
    reason: String,
    pauses: Pauses,
}

/// Monitors that failed although the driver had accepted them.
#[derive(Default)]
pub(super) struct Rests(Vec<Rest>);

impl Rests {
    /// Returns whether to tell the user, who hears about it once.
    pub(super) fn failed(&mut self, name: &str, reason: &str, now: u64) -> bool {
        let index = self.0.iter().position(|rest| rest.name == name);
        let index = index.unwrap_or_else(|| {
            self.0.push(Rest {
                name: name.to_owned(),
                reason: String::new(),
                pauses: Pauses::default(),
            });
            self.0.len() - 1
        });
        let rest = &mut self.0[index];
        reason.clone_into(&mut rest.reason);
        rest.pauses.failed(now)
    }

    /// Why the monitor on `name` rests now, and until when.
    pub(super) fn resting(&self, name: &str, now: u64) -> Option<(&str, u64)> {
        let rest = self.0.iter().find(|rest| rest.name == name)?;
        Some((&rest.reason, rest.pauses.until(now)?))
    }

    /// Whether the monitor on `name` failed since it was plugged in. Others go before it.
    pub(super) fn failed_before(&self, name: &str) -> bool {
        self.0.iter().any(|rest| rest.name == name)
    }

    /// One that was unplugged starts over.
    pub(super) fn keep(&mut self, connected: impl Fn(&str) -> bool) {
        self.0.retain(|rest| connected(&rest.name));
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn what_keeps_failing_soon_after_a_try_is_tried_ever_less_often() {
    let mut pauses = Pauses::default();
    let mut now = 1_000 * PAUSE_NS;
    assert_eq!(pauses.until(now), None);
    assert!(pauses.failed(now), "the first time");

    for pause in [1, 2, 4, 8, 16, 32, 32] {
        let next = now + pause * PAUSE_NS;
        assert_eq!(pauses.until(next - 1), Some(next));
        assert_eq!(pauses.until(next), None);
        // It starts, and fails with its first picture.
        now = next + PAUSE_NS / 100;
        assert!(!pauses.failed(now));
    }

    // After a day without trouble it starts over.
    let next_day = now + 40_000 * PAUSE_NS;
    assert!(pauses.failed(next_day));
    assert_eq!(pauses.until(next_day + 1), Some(next_day + PAUSE_NS));
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_monitor_rests_alone_and_is_told_about_once() {
    let mut rests = Rests::default();
    assert!(rests.failed("DP-1", "frame 7 refused", 0));
    assert_eq!(
        rests.resting("DP-1", 1),
        Some(("frame 7 refused", PAUSE_NS))
    );
    assert_eq!(rests.resting("DP-2", 1), None, "others go on");
    assert_eq!(rests.resting("DP-1", PAUSE_NS), None);
    assert!(rests.failed_before("DP-1"), "it waits behind the others");
    assert!(!rests.failed_before("DP-2"));

    // Every frame has another number in its message.
    assert!(!rests.failed("DP-1", "frame 9 refused", PAUSE_NS + 1));
    rests.keep(|name| name == "DP-1");
    assert!(rests.resting("DP-1", PAUSE_NS + 2).is_some());

    rests.keep(|_| false);
    assert_eq!(rests.resting("DP-1", PAUSE_NS + 2), None);
    assert!(rests.failed("DP-1", "frame 1 refused", PAUSE_NS + 3));
}
