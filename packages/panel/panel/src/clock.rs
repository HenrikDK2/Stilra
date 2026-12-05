use panel_system::TimeZone;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct ClockReading {
    pub month: String,
    pub full_date: String,
    pub local_date: panel_system::Date,
    pub hour24: String,
    pub hour12: String,
    pub minute: String,
    pub date: String,
    pub next_tick: Duration,
}

pub trait ClockSource {
    fn read(&self, now: SystemTime) -> ClockReading;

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
            month: local.date.month_year(),
            full_date: local.date.long_date(),
            local_date: local.date,
            hour24: local.hour24(),
            hour12: local.hour12(),
            minute: local.minute_text(),
            date: local.date.short_date(),
            next_tick: Duration::from_secs(until_minute as u64)
                - Duration::from_nanos(u64::from(elapsed.subsec_nanos())),
        }
    }
}
