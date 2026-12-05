//! Calendar popup state and geometry. Painting lives in `paint/calendar.rs`.

use panel_system::Date;
use stilra_ui::Rect;

/// Popup size including the 12 px notch on its left edge.
pub const SIZE: (i32, i32) = (316, 340);
const PAD: i32 = 14;
const BUTTON: i32 = 28;
const ROWS: i32 = 6;
const ROW_HEIGHT: i32 = 28;
const GRID_TOP: i32 = 150;
/// Width of the week-number column shown when `iso` is configured.
const WEEK_COLUMN: i32 = 24;

/// What the pointer can act on inside the popup.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Previous,
    Next,
    Today,
    Day(usize, usize),
}

/// Shown month, selected day and hover of the calendar popup. Reset on every open.
#[derive(Clone, Copy)]
pub struct Calendar {
    /// Today as of the last clock tick or paint; the shown month is relative to it.
    pub today: Date,
    /// Months away from the current month.
    offset: i32,
    pub selected: Option<Date>,
    /// Show the ISO week column; copied from the config at every paint.
    pub week_numbers: bool,
    pub hover: Option<Target>,
}

impl Calendar {
    pub fn new(today: Date) -> Self {
        Self {
            today,
            offset: 0,
            selected: None,
            week_numbers: false,
            hover: None,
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

    /// True while the shown month is not the current month.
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

    /// Applies a click, returning whether the popup needs repainting.
    pub fn click(&mut self, target: Option<Target>) -> bool {
        match target {
            None => return self.selected.take().is_some(),
            Some(Target::Previous) => self.step(-1),
            Some(Target::Next) => self.step(1),
            Some(Target::Today) => self.show_today(),
            Some(Target::Day(row, column)) => {
                let day = self.shown().month_grid()[row][column];
                let months = (day.year - self.today.year) * 12 + i32::from(day.month)
                    - i32::from(self.today.month);

                self.selected = Some(day);
                self.offset = months;
            }
        }

        true
    }
}

/// Rectangles of the popup body (the popup without its notch).
#[derive(Clone, Copy)]
pub struct Geometry {
    pub body: Rect,
    pub week_numbers: bool,
}

impl Geometry {
    pub fn time(&self) -> Rect {
        Rect::new(self.body.x + PAD, self.body.y + 10, 190, 52)
    }

    pub fn date(&self) -> Rect {
        Rect::new(
            self.body.x + PAD,
            self.body.y + 62,
            self.body.width - 2 * PAD,
            22,
        )
    }

    pub fn title(&self) -> Rect {
        Rect::new(self.body.x + PAD, self.body.y + 98, 150, BUTTON)
    }

    pub fn next(&self) -> Rect {
        let right = self.body.x + self.body.width - PAD;

        Rect::new(right - BUTTON, self.body.y + 98, BUTTON, BUTTON)
    }

    pub fn previous(&self) -> Rect {
        let next = self.next();

        Rect::new(next.x - BUTTON - 4, next.y, BUTTON, BUTTON)
    }

    /// Pill left of the previous button; only shown away from the current month.
    pub fn today(&self) -> Rect {
        let previous = self.previous();

        Rect::new(previous.x - 62, previous.y, 58, BUTTON)
    }

    fn grid_x(&self) -> i32 {
        self.body.x + PAD
    }

    fn grid_width(&self) -> i32 {
        self.body.width - 2 * PAD
    }

    fn column_offset(&self) -> i32 {
        if self.week_numbers { WEEK_COLUMN } else { 0 }
    }

    fn column_width(&self) -> i32 {
        (self.grid_width() - self.column_offset()) / 7
    }

    pub fn week_number(&self, row: usize) -> Rect {
        Rect::new(
            self.grid_x(),
            self.body.y + GRID_TOP + row as i32 * ROW_HEIGHT,
            WEEK_COLUMN,
            ROW_HEIGHT,
        )
    }

    pub fn column(&self, column: usize) -> Rect {
        Rect::new(
            self.grid_x() + self.column_offset() + column as i32 * self.column_width(),
            self.body.y + 128,
            self.column_width(),
            20,
        )
    }

    pub fn cell(&self, row: usize, column: usize) -> Rect {
        Rect::new(
            self.grid_x() + self.column_offset() + column as i32 * self.column_width(),
            self.body.y + GRID_TOP + row as i32 * ROW_HEIGHT,
            self.column_width(),
            ROW_HEIGHT,
        )
    }

    /// What lies under `(x, y)`; the today pill counts only while `away`.
    pub fn target_at(&self, x: i32, y: i32, away: bool) -> Option<Target> {
        if self.previous().contains(x, y) {
            return Some(Target::Previous);
        }

        if self.next().contains(x, y) {
            return Some(Target::Next);
        }

        if away && self.today().contains(x, y) {
            return Some(Target::Today);
        }

        (0..ROWS as usize)
            .flat_map(|row| (0..7).map(move |column| (row, column)))
            .find(|&(row, column)| self.cell(row, column).contains(x, y))
            .map(|(row, column)| Target::Day(row, column))
    }
}

impl crate::Screen {
    /// Handles a `wm_panel_v1` show request: the clock origin opens the calendar popup,
    /// the status origin toggles the dashboard.
    pub fn show(&mut self, origin: stilra_panel_protocol::panel::wm_panel_v1::Origin) {
        use stilra_panel_protocol::panel::wm_panel_v1::Origin;

        match origin {
            Origin::Clock => self.open_calendar(),
            Origin::Status => self.set_drawer(Some(origin)),
            _ => {}
        }
    }

    /// Closes the calendar popup when open, else opens it.
    pub fn toggle_calendar(&mut self) {
        if self.detail == Some(crate::popup::Detail::Calendar) {
            self.detail = None;
        } else {
            self.open_calendar();
        }
    }

    /// Opens the calendar popup on the current month. The dashboard closes first:
    /// one large surface at a time.
    pub fn open_calendar(&mut self) {
        self.set_drawer(None);
        self.calendar = crate::calendar::Calendar::new(self.calendar.today);
        self.detail = Some(crate::popup::Detail::Calendar);
    }
}
