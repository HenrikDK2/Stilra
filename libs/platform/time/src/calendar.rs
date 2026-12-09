const DAYS_PER_ERA: i64 = 146097;
const DAYS_PER_YEAR: i64 = 365;
const YEARS_PER_ERA: i64 = 400;
/// Days from 0000-03-01 to 1970-01-01.
const EPOCH_OFFSET_DAYS: i64 = 719468;
const DAYS_PER_WEEK: i64 = 7;

/// Proleptic Gregorian calendar date.
///
/// ```text
/// use stilra_time::TimeZone;
///
/// let date = TimeZone::utc().local_time(1_609_459_200).date;
/// assert_eq!((date.year, date.month, date.day), (2021, 1, 1));
/// assert_eq!(date.iso_week(), (2020, 53));
/// assert_eq!(date.month_grid()[0][4], date);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// Days since 1970-01-01, counted in March-based Gregorian eras of exactly
/// 400 years.
pub(crate) fn days(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let march_month = (i64::from(month) + 9) % 12;
    let within = year.rem_euclid(YEARS_PER_ERA);
    let days_before_year = within * DAYS_PER_YEAR + within / 4 - within / 100;
    let days_before_month = (153 * march_month + 2) / 5;

    year.div_euclid(YEARS_PER_ERA) * DAYS_PER_ERA
        + days_before_year
        + days_before_month
        + i64::from(day)
        - 1
        - EPOCH_OFFSET_DAYS
}

/// Inverse of [`days`].
pub(crate) fn date(days: i64) -> Date {
    let shifted = days + EPOCH_OFFSET_DAYS;
    let within_era = shifted.rem_euclid(DAYS_PER_ERA);
    let year =
        (within_era - within_era / 1460 + within_era / 36524 - within_era / 146096) / DAYS_PER_YEAR;
    let ordinal = within_era - (year * DAYS_PER_YEAR + year / 4 - year / 100);
    let march_month = (5 * ordinal + 2) / 153;
    let month = ((march_month + 2) % 12 + 1) as u8;
    let era_year = shifted.div_euclid(DAYS_PER_ERA) * YEARS_PER_ERA + year;

    Date {
        year: (era_year + i64::from(month <= 2)) as i32,
        month,
        day: (ordinal - (153 * march_month + 2) / 5 + 1) as u8,
    }
}

const MONTH_NAMES: [&str; 12] = [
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
const WEEKDAY_NAMES: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl Date {
    /// Position in a Monday-first week, 0 for Monday to 6 for Sunday.
    pub fn weekday(self) -> usize {
        // Day 0, 1970-01-01, was a Thursday.
        (days(self.year, self.month, self.day) + 3).rem_euclid(DAYS_PER_WEEK) as usize
    }

    /// English month name, such as `December`.
    pub fn month_name(self) -> &'static str {
        MONTH_NAMES[usize::from(self.month - 1)]
    }

    /// A compact date, such as `6 Dec 2026`.
    pub fn day_month_year(self) -> String {
        format!("{} {} {}", self.day, &self.month_name()[..3], self.year)
    }

    /// English weekday name, such as `Saturday`.
    pub fn weekday_name(self) -> &'static str {
        WEEKDAY_NAMES[self.weekday()]
    }

    /// `December 2026`.
    ///
    /// ```text
    /// use stilra_time::TimeZone;
    ///
    /// let date = TimeZone::utc().local_time(1_609_459_200).date;
    /// assert_eq!(date.month_year(), "January 2021");
    /// ```
    pub fn month_year(self) -> String {
        format!("{} {}", self.month_name(), self.year)
    }

    /// `Friday, 1 January`.
    ///
    /// ```text
    /// use stilra_time::TimeZone;
    ///
    /// let date = TimeZone::utc().local_time(1_609_459_200).date;
    /// assert_eq!(date.long_date(), "Friday, 1 January");
    /// ```
    pub fn long_date(self) -> String {
        format!(
            "{}, {} {}",
            self.weekday_name(),
            self.day,
            self.month_name()
        )
    }

    /// `FRI 01`: upper-case weekday abbreviation and zero-padded day.
    ///
    /// ```text
    /// use stilra_time::TimeZone;
    ///
    /// let date = TimeZone::utc().local_time(1_609_459_200).date;
    /// assert_eq!(date.short_date(), "FRI 01");
    /// ```
    pub fn short_date(self) -> String {
        let name = self.weekday_name()[..3].to_uppercase();

        format!("{name} {:02}", self.day)
    }

    /// ISO 8601 `(week_year, week_number)`.
    pub fn iso_week(self) -> (i32, u8) {
        let day = days(self.year, self.month, self.day);

        // The week belongs to the year containing its Thursday.
        let thursday = day + 3 - (day + 3).rem_euclid(DAYS_PER_WEEK);
        let year = date(thursday).year;
        let week = (thursday - days(year, 1, 1)) / DAYS_PER_WEEK + 1;

        (year, week as u8)
    }

    /// Six Monday-first rows including adjacent months.
    pub fn month_grid(self) -> [[Date; 7]; 6] {
        let first = days(self.year, self.month, 1);
        let monday = first - (first + 3).rem_euclid(DAYS_PER_WEEK);

        std::array::from_fn(|week| {
            std::array::from_fn(|weekday| {
                let offset = week as i64 * DAYS_PER_WEEK + weekday as i64;

                date(monday + offset)
            })
        })
    }
}
