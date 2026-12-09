use crate::calendar::{Date, date};
use crate::zone::TimeZone;

use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_HOUR: i64 = 3600;
const SECONDS_PER_DAY: i64 = 86400;

/// Wall-clock date and time of day in one time zone.
///
/// ```text
/// use stilra_time::LocalTime;
///
/// let now = LocalTime::now();
/// let name = format!("Screenshot from {}.png", now.file_stamp());
/// assert!(name.starts_with("Screenshot from 20"));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl LocalTime {
    /// The current time in the system zone (`TZ`, else `/etc/localtime`).
    /// Falls back to UTC when the zone cannot be read.
    pub fn now() -> Self {
        let zone = TimeZone::load().unwrap_or_else(|_| TimeZone::utc());
        Self::now_in(&zone)
    }

    /// The current local time using an already loaded time zone.
    pub fn now_in(zone: &TimeZone) -> Self {
        let unix_seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64);

        zone.local_time(unix_seconds)
    }

    /// `Today 21:12` on the given local day, otherwise `6 Dec 2026`.
    pub fn compact(self, today: Date) -> String {
        if self.date == today {
            format!("Today {:02}:{:02}", self.hour, self.minute)
        } else {
            self.date.day_month_year()
        }
    }

    /// Splits seconds since 1970-01-01 00:00 on the local wall clock.
    pub(crate) fn from_local_seconds(seconds: i64) -> Self {
        let in_day = seconds.rem_euclid(SECONDS_PER_DAY);

        Self {
            date: date(seconds.div_euclid(SECONDS_PER_DAY)),
            hour: (in_day / SECONDS_PER_HOUR) as u8,
            minute: (in_day % SECONDS_PER_HOUR / SECONDS_PER_MINUTE) as u8,
            second: (in_day % SECONDS_PER_MINUTE) as u8,
        }
    }

    /// `YYYY-MM-DD HH-MM-SS`, safe in file names.
    ///
    /// ```text
    /// use stilra_time::TimeZone;
    ///
    /// let time = TimeZone::utc().local_time(1_609_459_200);
    /// assert_eq!(time.file_stamp(), "2021-01-01 00-00-00");
    /// ```
    pub fn file_stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
            self.date.year, self.date.month, self.date.day, self.hour, self.minute, self.second,
        )
    }

    /// Hour on a 12-hour clock, `01` to `12`.
    ///
    /// ```text
    /// use stilra_time::TimeZone;
    ///
    /// let afternoon = TimeZone::utc().local_time(1_609_459_200 + 15 * 3600);
    /// assert_eq!(afternoon.hour12(), "03");
    /// ```
    pub fn hour12(&self) -> String {
        format!("{:02}", (self.hour + 11) % 12 + 1)
    }

    /// Hour on a 24-hour clock, `00` to `23`.
    pub fn hour24(&self) -> String {
        format!("{:02}", self.hour)
    }

    /// Minute, `00` to `59`.
    pub fn minute_text(&self) -> String {
        format!("{:02}", self.minute)
    }
}

impl fmt::Display for LocalTime {
    /// `YYYY-MM-DD HH:MM:SS`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.date.year, self.date.month, self.date.day, self.hour, self.minute, self.second,
        )
    }
}
