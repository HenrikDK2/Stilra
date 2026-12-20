use crate::Date;

/// Calendar month navigation with an optional selected day.
/// The shown month stays relative to today as the clock advances.
///
/// ```text
/// use stilra_time::{MonthSelection, TimeZone};
/// let today = TimeZone::utc().local_time(1_609_459_200).date;
/// let mut month = MonthSelection::new(today);
/// month.step(1);
/// assert_eq!(month.shown().month, 2);
/// ```
#[derive(Clone, Copy)]
pub struct MonthSelection {
    pub today: Date,
    pub selected: Option<Date>,
    offset: i32,
}

impl MonthSelection {
    pub fn new(today: Date) -> Self {
        Self {
            today,
            selected: None,
            offset: 0,
        }
    }

    /// Preserve the chosen date when today's month changes.
    pub fn set_today(&mut self, today: Date) {
        self.today = today;
        if let Some(selected) = self.selected {
            self.select(selected);
        }
    }

    /// First day of the shown month.
    pub fn shown(&self) -> Date {
        let index = self.today.year * 12 + i32::from(self.today.month) - 1 + self.offset;

        Date {
            year: index.div_euclid(12),
            month: index.rem_euclid(12) as u8 + 1,
            day: 1,
        }
    }

    pub fn away(&self) -> bool {
        self.offset != 0
    }

    pub fn step(&mut self, months: i32) {
        self.offset += months;
        self.selected = None;
    }

    pub fn show_today(&mut self) {
        self.offset = 0;
        self.selected = None;
    }

    /// Select a date and show its month, including dates in adjacent months.
    pub fn select(&mut self, day: Date) {
        self.offset =
            (day.year - self.today.year) * 12 + i32::from(day.month) - i32::from(self.today.month);
        self.selected = Some(day);
    }
}

#[test]
fn selected_month_survives_midnight_and_year_rollover() {
    let mut month = MonthSelection::new(Date {
        year: 2026,
        month: 1,
        day: 31,
    });
    let selection = Date {
        year: 2026,
        month: 3,
        day: 14,
    };
    month.select(selection);
    for today in [
        Date {
            year: 2026,
            month: 2,
            day: 1,
        },
        Date {
            year: 2027,
            month: 1,
            day: 1,
        },
        selection,
    ] {
        month.set_today(today);
        assert_eq!(month.selected, Some(selection));
        assert_eq!(
            month.shown(),
            Date {
                day: 1,
                ..selection
            }
        );
        assert_eq!(month.away(), today != selection);
    }
    month.show_today();
    month.set_today(Date {
        year: 2026,
        month: 4,
        day: 1,
    });
    assert_eq!(month.shown().month, 4);
}
