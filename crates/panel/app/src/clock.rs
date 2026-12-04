use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct ClockReading {
    pub local_date: panel_system::Date,
    pub hour24: String,
    pub hour12: String,
    pub minute: String,
    pub date: String,
    pub next_tick: Duration,
}

pub trait ClockSource {
    fn read(&self, now: SystemTime) -> ClockReading;

    fn arm_minute(&self, timer: &wm_sys::event::Timer) -> std::io::Result<ClockReading> {
        let now = SystemTime::now();
        let start = wm_sys::time::monotonic_ns();
        let clock = self.read(now);
        timer.set_at(start + clock.next_tick.as_nanos() as u64)?;

        Ok(clock)
    }
}

impl ClockSource for panel_system::clock::Clock {
    fn read(&self, now: SystemTime) -> ClockReading {
        let elapsed = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let seconds = elapsed.as_secs() as i64;
        let local = self.local(seconds);
        let weekdays = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
        let column = local
            .date
            .month_grid()
            .into_iter()
            .find_map(|week| week.iter().position(|date| *date == local.date))
            .expect("current date is in its month grid");
        let until_minute = self.next_minute(seconds) - seconds;

        ClockReading {
            local_date: local.date,
            hour24: format!("{:02}", local.hour),
            hour12: format!("{:02}", (local.hour + 11) % 12 + 1),
            minute: format!("{:02}", local.minute),
            date: format!("{} {:02}", weekdays[column], local.date.day),
            next_tick: Duration::from_secs(until_minute as u64)
                - Duration::from_nanos(u64::from(elapsed.subsec_nanos())),
        }
    }
}
