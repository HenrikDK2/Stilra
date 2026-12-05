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
        let months = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let days = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ];
        let month = months[usize::from(local.date.month - 1)];

        ClockReading {
            month: format!("{month} {}", local.date.year),
            full_date: format!("{}, {} {month}", days[column], local.date.day),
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
