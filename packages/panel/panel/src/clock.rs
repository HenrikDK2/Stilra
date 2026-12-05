use panel_system::TimeZone;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

impl crate::State {
    /// The clock moved to a new minute: clock widgets, live timers, finished launches.
    pub(crate) fn minute_tick(&mut self, content: &mut crate::Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.calendar.today = content.clock.local_date;
            screen.invalidate_clock();
        }

        self.live.tick();
        content.dock.reap();
    }
}

pub struct ClockReading {
    pub full_date: String,
    pub local_date: panel_system::Date,
    pub hour24: String,
    pub hour12: String,
    pub minute: String,
    pub next_tick: Duration,
}

pub trait ClockSource {
    fn read(&self, now: SystemTime) -> ClockReading;

    /// Starts the minute clock. Pixel comparison flows can use a fixed reading without a timer.
    fn start(&self, timer: &stilra_sys::event::Timer) -> std::io::Result<ClockReading> {
        if std::env::var_os("WM_TEST_FREEZE_PANEL_CLOCK").is_some() {
            return Ok(self.read(UNIX_EPOCH));
        }

        self.arm_minute(timer)
    }

    fn arm_minute(&self, timer: &stilra_sys::event::Timer) -> std::io::Result<ClockReading> {
        let now = SystemTime::now();
        let start = stilra_sys::time::monotonic_ns();
        let clock = self.read(now);
        timer.set_at(start + clock.next_tick.as_nanos() as u64)?;

        Ok(clock)
    }
}

impl ClockSource for TimeZone {
    fn read(&self, now: SystemTime) -> ClockReading {
        let elapsed = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let seconds = elapsed.as_secs() as i64;
        let local = self.local_time(seconds);
        let until_minute = self.next_minute(seconds) - seconds;

        ClockReading {
            full_date: local.date.long_date(),
            local_date: local.date,
            hour24: local.hour24(),
            hour12: local.hour12(),
            minute: local.minute_text(),
            next_tick: Duration::from_secs(until_minute as u64)
                - Duration::from_nanos(u64::from(elapsed.subsec_nanos())),
        }
    }
}
