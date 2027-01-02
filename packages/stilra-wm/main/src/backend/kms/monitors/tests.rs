use stilra_sys::event::Poll;
use wm_backend_kms::monitors::Monitors;
use wm_kms_timing::wait::Wait;

const MS: u64 = 1_000_000;
const SECOND: u64 = 1000 * MS;

/// A session whose monitors are all dark: when it probes, looks and wakes up.
struct Dark<'a> {
    monitors: Monitors<'a>,
    wait: Wait,
    now: u64,
    probes: usize,
    wakeups: usize,
}

impl Dark<'_> {
    /// Ten milliseconds a pass until `end`; every look ends with `outcome`. Returns the times
    /// of the looks.
    fn run(&mut self, end: u64, outcome: impl Fn(&mut Wait, u64)) -> Vec<u64> {
        let mut looks = Vec::new();

        while self.now < end {
            let now = self.now;
            self.monitors.arm().unwrap();
            let due = self.monitors.armed.is_some_and(|at| at <= now);
            self.wakeups += usize::from(due || self.wait.due(|| now));

            if self.monitors.settle.take(now) {
                self.probes += 1;
                // The monitors answered.
                self.monitors.look = true;
            }

            if self.monitors.take_look(now) {
                self.wait.look_now();
            }

            if self.wait.due(|| now) {
                looks.push(now);
                outcome(&mut self.wait, now);
                self.monitors.forget_look();
            }

            self.now += 10 * MS;
        }

        looks
    }
}

/// Each look must not cause the next one: the session would spin until a monitor returns.
#[stilra_unit::test]
fn a_session_without_a_lit_monitor_sleeps_between_its_looks() {
    let poll = Poll::new().unwrap();
    let mut dark = Dark {
        monitors: Monitors::new(&poll).unwrap(),
        wait: Wait::default(),
        now: SECOND,
        probes: 0,
        wakeups: 0,
    };
    dark.wait.put_off(0);

    // Nothing is connected. The look every new session starts with, then one a second.
    let looks = dark.run(61 * SECOND, Wait::put_off);
    assert_eq!(looks[..3], [1, 2, 3].map(|second| second * SECOND));
    assert_eq!((looks.len(), dark.probes, dark.wakeups), (60, 0, 60));

    // A dock announces its monitors twice: one probe, and one look at once.
    dark.monitors.settle.event(dark.now + 300 * MS);
    dark.monitors.settle.event(dark.now + 400 * MS);
    let looks = dark.run(63 * SECOND, Wait::put_off);
    let plugged = 61 * SECOND + 550 * MS;
    assert_eq!(looks, [61 * SECOND, plugged, plugged + SECOND]);
    assert_eq!((dark.probes, dark.wakeups), (1, 63));

    // A monitor is there but refuses its picture, and the look it asked for is void.
    dark.monitors.look_now();
    let looks = dark.run(101 * SECOND, |wait, now| {
        wait.found();
        wait.refused(now);
    });
    let pauses: Vec<_> = looks.windows(2).map(|two| two[1] - two[0]).collect();
    assert_eq!(pauses, [1, 2, 4, 8, 16].map(|pause| pause * SECOND));
    assert_eq!((dark.probes, dark.wakeups), (1, 69));
}
