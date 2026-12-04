use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct ClockReading {
    pub hour24: String,
    pub hour12: String,
    pub minute: String,
    pub date: String,
    pub next_tick: Duration,
}

pub trait ClockSource {
    fn read(&self, now: SystemTime) -> ClockReading;
}

// Temporary provider until panel-system supplies local civil time.
pub struct UtcClock;

impl ClockSource for UtcClock {
    fn read(&self, now: SystemTime) -> ClockReading {
        let elapsed = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let seconds = elapsed.as_secs();
        let hour = seconds / 3600 % 24;
        let day = seconds / 86400;
        let weekday = ["THU", "FRI", "SAT", "SUN", "MON", "TUE", "WED"][(day % 7) as usize];

        // March-based Gregorian day of month (civil_from_days).
        let era_day = (day + 719468) % 146097;
        let year = (era_day - era_day / 1460 + era_day / 36524 - era_day / 146096) / 365;
        let year_day = era_day - (365 * year + year / 4 - year / 100);
        let month = (5 * year_day + 2) / 153;
        let month_day = year_day - (153 * month + 2) / 5 + 1;

        ClockReading {
            hour24: format!("{hour:02}"),
            hour12: format!("{:02}", (hour + 11) % 12 + 1),
            minute: format!("{:02}", seconds / 60 % 60),
            date: format!("{weekday} {month_day:02}"),
            next_tick: Duration::from_secs(60 - seconds % 60)
                - Duration::from_nanos(u64::from(elapsed.subsec_nanos())),
        }
    }
}
