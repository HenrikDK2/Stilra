use crate::calendar::{date, days};

#[derive(Debug)]
pub(crate) struct Rule {
    standard: i32,
    summer: i32,
    start: Boundary,
    end: Boundary,
}

#[derive(Debug)]
struct Boundary {
    month: u8,
    week: u8,
    weekday: u8,
    seconds: i32,
}

fn seconds(text: &str) -> Option<i32> {
    let sign = if text.starts_with('-') { -1 } else { 1 };
    let mut parts = text.trim_start_matches(['-', '+']).split(':');
    let hour: u16 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next().unwrap_or("0").parse().ok()?;
    let second: u8 = parts.next().unwrap_or("0").parse().ok()?;
    (parts.next().is_none() && minute < 60 && second < 60)
        .then_some(sign * (i32::from(hour) * 3600 + i32::from(minute) * 60 + i32::from(second)))
}

fn name_offset(text: &str) -> Option<(Option<i32>, &str)> {
    let rest = if let Some(quoted) = text.strip_prefix('<') {
        quoted.split_once('>')?.1
    } else {
        let rest = text.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        if rest.len() == text.len() {
            return None;
        }
        rest
    };
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '+' | '-')))
        .unwrap_or(rest.len());
    let offset = if end == 0 {
        None
    } else {
        Some(-seconds(&rest[..end])?)
    };
    Some((offset, &rest[end..]))
}

impl Boundary {
    fn parse(text: &str) -> Option<Self> {
        let (rule, time) = text.split_once('/').unwrap_or((text, "2"));
        let mut parts = rule.strip_prefix('M')?.split('.');
        let month = parts.next()?.parse().ok()?;
        let week = parts.next()?.parse().ok()?;
        let weekday = parts.next()?.parse().ok()?;
        if parts.next().is_some()
            || !(1..=12).contains(&month)
            || !(1..=5).contains(&week)
            || weekday > 6
        {
            return None;
        }
        Some(Self {
            month,
            week,
            weekday,
            seconds: seconds(time)?,
        })
    }
    fn instant(&self, year: i32, prior: i32) -> i64 {
        let first = days(year, self.month, 1);
        let mut day = first
            + (i64::from(self.weekday) - first - 4).rem_euclid(7)
            + 7 * i64::from(self.week - 1);
        if date(day).month != self.month {
            day -= 7;
        }
        day * 86400 + i64::from(self.seconds - prior)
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
            summer: summer.unwrap_or(standard + 3600),
            start: Boundary::parse(start)?,
            end: Boundary::parse(end)?,
        })
    }
    pub(crate) fn offset(&self, time: i64) -> i32 {
        let year = date(
            time.saturating_add(i64::from(self.standard))
                .div_euclid(86400),
        )
        .year;
        let start = self.start.instant(year, self.standard);
        let end = self.end.instant(year, self.summer);
        let summer = if start < end {
            (start..end).contains(&time)
        } else {
            time >= start || time < end
        };
        if summer { self.summer } else { self.standard }
    }
}
