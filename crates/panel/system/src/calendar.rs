#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

// Count days in March-based Gregorian eras, each exactly 400 years.
pub(crate) fn days(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let march_month = (i64::from(month) + 9) % 12;
    let within = year.rem_euclid(400);
    year.div_euclid(400) * 146097 + within * 365 + within / 4 - within / 100
        + (153 * march_month + 2) / 5
        + i64::from(day)
        - 1
        - 719468
}

pub(crate) fn date(days: i64) -> Date {
    let shifted = days + 719468;
    let within = shifted.rem_euclid(146097);
    let year = (within - within / 1460 + within / 36524 - within / 146096) / 365;
    let ordinal = within - (year * 365 + year / 4 - year / 100);
    let march_month = (5 * ordinal + 2) / 153;
    let month = ((march_month + 2) % 12 + 1) as u8;
    Date {
        year: (shifted.div_euclid(146097) * 400 + year + i64::from(month <= 2)) as i32,
        month,
        day: (ordinal - (153 * march_month + 2) / 5 + 1) as u8,
    }
}

impl Date {
    pub fn iso_week(self) -> (i32, u8) {
        let day = days(self.year, self.month, self.day);
        let thursday = day + 3 - (day + 3).rem_euclid(7);
        let year = date(thursday).year;
        (year, ((thursday - days(year, 1, 1)) / 7 + 1) as u8)
    }

    /// Six Monday-first rows including adjacent months.
    pub fn month_grid(self) -> [[Date; 7]; 6] {
        let first = days(self.year, self.month, 1);
        let monday = first - (first + 3).rem_euclid(7);
        std::array::from_fn(|week| {
            std::array::from_fn(|day| date(monday + (week * 7 + day) as i64))
        })
    }
}
