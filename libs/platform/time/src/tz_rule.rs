use crate::calendar::{date, days};

const SECONDS_PER_HOUR: i32 = 3600;
const SECONDS_PER_MINUTE: i32 = 60;
const SECONDS_PER_DAY: i64 = 86400;

/// Local time of day when a transition happens, if the rule omits it.
const DEFAULT_TRANSITION_TIME: &str = "2";

/// Sunday-based weekday of day number 0, 1970-01-01, a Thursday.
const EPOCH_WEEKDAY: i64 = 4;
const DAYS_PER_WEEK: i64 = 7;

/// POSIX TZ footer rule, such as `CET-1CEST,M3.5.0,M10.5.0/3`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rule {
    /// Seconds east of UTC outside summer time.
    standard: i32,
    /// Seconds east of UTC during summer time.
    summer: i32,
    start: Boundary,
    end: Boundary,
}

/// Yearly summer-time switch: a day plus a local time of day.
#[derive(Clone, Copy, Debug)]
struct Boundary {
    day: RuleDay,
    seconds: i32,
}

/// How a rule names the day of a transition.
#[derive(Clone, Copy, Debug)]
enum RuleDay {
    /// `Mm.w.d`: weekday `weekday` of week `week` (5 means last) in `month`.
    MonthWeek { month: u8, week: u8, weekday: u8 },
    /// `Jn`: day 1..=365, February 29 never counted.
    Julian(u16),
    /// `n`: day 0..=365, February 29 counted in leap years.
    Ordinal(u16),
}

/// Parse `[+-]hh[:mm[:ss]]` into signed seconds.
fn seconds(text: &str) -> Option<i32> {
    let sign = if text.starts_with('-') { -1 } else { 1 };
    let mut parts = text.trim_start_matches(['-', '+']).split(':');
    let hour: u16 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next().unwrap_or("0").parse().ok()?;
    let second: u8 = parts.next().unwrap_or("0").parse().ok()?;
    let valid = parts.next().is_none() && minute < 60 && second < 60;
    let total = i32::from(hour) * SECONDS_PER_HOUR
        + i32::from(minute) * SECONDS_PER_MINUTE
        + i32::from(second);

    valid.then_some(sign * total)
}

/// Parse a zone name and optional offset, returning the offset east of UTC
/// (POSIX signs are west-positive) and the remaining text.
fn name_offset(text: &str) -> Option<(Option<i32>, &str)> {
    let rest = if let Some(quoted) = text.strip_prefix('<') {
        quoted.split_once('>')?.1
    } else {
        let rest = text.trim_start_matches(|c: char| c.is_ascii_alphabetic());

        // A bare offset without a name is not valid.
        if rest.len() == text.len() {
            return None;
        }

        rest
    };
    let offset_len = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '+' | '-')))
        .unwrap_or(rest.len());
    let offset = if offset_len == 0 {
        None
    } else {
        Some(-seconds(&rest[..offset_len])?)
    };

    Some((offset, &rest[offset_len..]))
}

impl RuleDay {
    fn parse(rule: &str) -> Option<Self> {
        if let Some(julian) = rule.strip_prefix('J') {
            let day = julian.parse().ok()?;

            return (1..=365).contains(&day).then_some(Self::Julian(day));
        }

        if !rule.starts_with('M') {
            let day = rule.parse().ok()?;

            return (day <= 365).then_some(Self::Ordinal(day));
        }

        Self::parse_month_week(rule.strip_prefix('M')?)
    }

    /// Parse the `m.w.d` part of an `Mm.w.d` rule.
    fn parse_month_week(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let month = parts.next()?.parse().ok()?;
        let week = parts.next()?.parse().ok()?;
        let weekday = parts.next()?.parse().ok()?;
        let valid = parts.next().is_none()
            && (1..=12).contains(&month)
            && (1..=5).contains(&week)
            && weekday <= 6;

        valid.then_some(Self::MonthWeek {
            month,
            week,
            weekday,
        })
    }

    fn days(&self, year: i32) -> i64 {
        match *self {
            Self::Ordinal(day) => days(year, 1, 1) + i64::from(day),
            Self::Julian(day) => {
                let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                let after_february = leap && day >= 60;

                days(year, 1, 1) + i64::from(day) - 1 + i64::from(after_february)
            }
            Self::MonthWeek {
                month,
                week,
                weekday,
            } => {
                let first = days(year, month, 1);
                let first_match =
                    (i64::from(weekday) - first - EPOCH_WEEKDAY).rem_euclid(DAYS_PER_WEEK);
                let day = first + first_match + DAYS_PER_WEEK * i64::from(week - 1);

                // Week 5 means "last": step back when it spills into next month.
                if date(day).month != month {
                    day - DAYS_PER_WEEK
                } else {
                    day
                }
            }
        }
    }
}

impl Boundary {
    fn parse(text: &str) -> Option<Self> {
        let (rule, time) = text
            .split_once('/')
            .unwrap_or((text, DEFAULT_TRANSITION_TIME));
        Some(Self {
            day: RuleDay::parse(rule)?,
            seconds: seconds(time)?,
        })
    }

    /// Unix time of the switch in `year`; `prior_offset` is the offset in
    /// effect just before it.
    fn instant(&self, year: i32, prior_offset: i32) -> i64 {
        self.day.days(year) * SECONDS_PER_DAY + i64::from(self.seconds - prior_offset)
    }
}

impl Rule {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (names, rules) = text.split_once(',')?;
        let (start, end) = rules.split_once(',')?;
        let (standard, rest) = name_offset(names)?;
        let standard = standard?;
        let (summer, rest) = name_offset(rest)?;

        if !rest.is_empty() {
            return None;
        }

        Some(Self {
            standard,
            summer: summer.unwrap_or(standard + SECONDS_PER_HOUR),
            start: Boundary::parse(start)?,
            end: Boundary::parse(end)?,
        })
    }

    /// UTC offset in seconds at Unix time `time`.
    pub(crate) fn offset(&self, time: i64) -> i32 {
        // Find the latest start and end independently. Shift back to the
        // rule day before choosing its year, including negative start times.
        let latest = |boundary: &Boundary, prior: i32| {
            let local_day = time
                .saturating_sub(i64::from(boundary.seconds - prior))
                .div_euclid(SECONDS_PER_DAY);
            let year = date(local_day).year;
            let instant = boundary.instant(year, prior);
            if instant <= time {
                instant
            } else {
                boundary.instant(year.saturating_sub(1), prior)
            }
        };
        let in_summer = latest(&self.start, self.standard) > latest(&self.end, self.summer);

        if in_summer {
            self.summer
        } else {
            self.standard
        }
    }
}

#[test]
fn transition_crosses_into_the_adjacent_year() {
    let rule = Rule::parse("STD-5:30DST,J1/-2,J60/0").unwrap();
    let start = days(2024, 1, 1) * SECONDS_PER_DAY - 27_000;
    assert_eq!(rule.offset(start - 1), 19800);
    assert_eq!(rule.offset(start), 23400);
    let march = days(2024, 3, 1) * SECONDS_PER_DAY - 23400;
    assert_eq!(rule.offset(march - 1), 23400);
    assert_eq!(rule.offset(march), 19800);
    let southern = Rule::parse("STD0DST,J300,J1/0").unwrap();
    let end = days(2025, 1, 1) * SECONDS_PER_DAY - 3600;
    assert_eq!(southern.offset(end - 1), 3600);
    assert_eq!(southern.offset(end), 0);
}
