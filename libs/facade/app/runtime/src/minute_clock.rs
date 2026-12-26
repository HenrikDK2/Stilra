use std::{
    cell::Cell,
    io,
    os::fd::{AsFd, BorrowedFd},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use stilra_sys::event::SuspendTimer;
use stilra_time::{Date, TimeZone};

/// Text and date for a view that repaints once a minute.
///
/// ```text
/// use std::time::UNIX_EPOCH;
/// use stilra_app_runtime::ClockReading;
/// use stilra_time::TimeZone;
/// let reading = ClockReading::at(&TimeZone::utc(), UNIX_EPOCH);
/// assert_eq!(reading.hour24, "00");
/// ```
pub struct ClockReading {
    pub full_date: String,
    pub local_date: Date,
    pub hour24: String,
    pub hour12: String,
    pub minute: String,
}

impl ClockReading {
    pub fn at(zone: &TimeZone, now: SystemTime) -> Self {
        let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;

        Self::from_seconds(zone, seconds)
    }

    fn from_seconds(zone: &TimeZone, seconds: i64) -> Self {
        let local = zone.local_time(seconds);

        Self {
            full_date: local.date.long_date(),
            local_date: local.date,
            hour24: local.hour24(),
            hour12: local.hour12(),
            minute: local.minute_text(),
        }
    }
}

/// One timer paced to local minute boundaries. Register it with Runtime::on_readable.
///
/// ```no_run
/// use stilra_app_runtime::{ClockReading, MinuteClock, Runtime};
/// use stilra_time::TimeZone;
/// # fn example(
/// #     runtime: &mut Runtime<'_, ClockReading>,
/// # ) -> std::io::Result<()> {
/// let zone = TimeZone::load()?;
/// let clock = MinuteClock::new()?;
/// let initial = clock.start(&zone)?;
/// runtime.on_readable(clock, move |reading, clock| {
///     *reading = clock.tick(&zone)?;
///     Ok(true)
/// })?;
/// # Ok(()) }
/// ```
pub struct MinuteClock {
    timer: SuspendTimer,
    deadline: Cell<u64>,
}

impl MinuteClock {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            timer: SuspendTimer::new()?,
            deadline: Cell::new(0),
        })
    }

    /// Read the current display text and arm the next local minute boundary.
    pub fn start(&self, zone: &TimeZone) -> io::Result<ClockReading> {
        let cap = stilra_sys::test_string!("WM_TEST_PANEL_CLOCK_FIRST_NS")
            .and_then(|value| value.parse::<u64>().ok());
        self.arm(zone, cap)
    }

    fn arm(&self, zone: &TimeZone, cap: Option<u64>) -> io::Result<ClockReading> {
        let now = SystemTime::now();
        let start = stilra_sys::time::monotonic_ns();
        let elapsed = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let seconds = elapsed.as_secs() as i64;
        let reading = ClockReading::from_seconds(zone, seconds);
        let until_minute = zone.next_minute(seconds) - seconds;
        let delay = Duration::from_secs(until_minute as u64)
            - Duration::from_nanos(u64::from(elapsed.subsec_nanos()));
        let delay = delay.as_nanos() as u64;
        let deadline = start + cap.map_or(delay, |cap| delay.min(cap));
        self.timer.set(
            deadline
                .saturating_sub(stilra_sys::time::monotonic_ns())
                .max(1),
        )?;
        self.deadline.set(deadline);

        Ok(reading)
    }

    /// Consume the readiness event, update the reading and arm the next tick.
    pub fn tick(&mut self, zone: &TimeZone) -> io::Result<ClockReading> {
        crate::profiling::stage("service:panel-clock", [0; 3], || {
            self.timer.consume()?;
            crate::profiling::wire_milestone("service:minute-clock-fire", || {
                [self.deadline.get(), 0, 0, 0]
            });

            self.arm(zone, None)
        })
    }
}

impl AsFd for MinuteClock {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.timer.as_fd()
    }
}

#[test]
fn minute_deadline_runs_across_suspend() {
    use std::os::fd::AsRawFd;
    let clock = MinuteClock::new().unwrap();
    clock.start(&TimeZone::utc()).unwrap();
    let fd = clock.as_fd().as_raw_fd();
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).unwrap();
    assert!(info.lines().any(|line| {
        line.strip_prefix("clockid:")
            .is_some_and(|id| id.trim() == "7")
    }));
    assert!(clock.deadline.get() > 0);
}
