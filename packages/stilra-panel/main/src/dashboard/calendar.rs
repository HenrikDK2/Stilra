//! Calendar popup state and geometry. Painting lives in `paint/calendar.rs`.

use crate::{dashboard::drawer::PAD, dashboard::popup::Detail};

use panel_system::{Date, MonthSelection};
use stilra_ui::{
    Rect, ViewportGrid,
    interact::{PointerFeedback, PointerHit},
};

/// The calendar keeps its own width; the dashboard column is wider.
const WIDTH: i32 = 332;
/// Popup size.
pub const SIZE: (i32, i32) = (WIDTH, GRID_TOP + ROWS * ROW_HEIGHT + PAD);
const BUTTON: i32 = 28;
const ROWS: i32 = 6;
const COLUMNS: usize = 7;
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

/// Shown month, selected day and hover. A fresh popup starts in the current month.
#[derive(Clone, Copy)]
pub struct Calendar {
    pub month: MonthSelection,
    /// Show the ISO week column; copied from the config at every paint.
    pub week_numbers: bool,
    pub pointer: PointerFeedback<Target>,
    pub focus: Option<Target>,
}

impl Calendar {
    pub fn new(today: Date) -> Self {
        Self {
            month: MonthSelection::new(today),
            week_numbers: false,
            pointer: PointerFeedback::default(),
            focus: None,
        }
    }

    pub fn tab(&mut self, reverse: bool) {
        let last = 2 + ROWS as usize * COLUMNS;
        let first = if self.month.away() { 0 } else { 1 };

        let index = match self.focus {
            Some(Target::Today) => 0,
            Some(Target::Previous) => 1,
            Some(Target::Next) => 2,
            Some(Target::Day(row, column)) => 3 + row * COLUMNS + column,
            None if reverse => first,
            None => last,
        };

        let next = if reverse {
            if index <= first { last } else { index - 1 }
        } else if index >= last {
            first
        } else {
            index + 1
        };
        self.focus = Some(match next {
            0 => Target::Today,
            1 => Target::Previous,
            2 => Target::Next,
            day => Target::Day((day - 3) / COLUMNS, (day - 3) % COLUMNS),
        });
    }

    pub fn keep_focus_visible(&mut self) {
        if self.focus == Some(Target::Today) && !self.month.away() {
            self.focus = Some(Target::Next);
        }
    }

    pub fn hit(&self, body: Rect, position: Option<(f64, f64)>) -> PointerHit<Target> {
        let geometry = Geometry {
            body,
            week_numbers: self.week_numbers,
        };

        position
            .and_then(|(x, y)| {
                geometry.target_at(x.floor() as i32, y.floor() as i32, self.month.away())
            })
            .map_or(PointerHit::None, PointerHit::Action)
    }

    /// Applies a click, returning whether the popup needs repainting.
    pub fn click(&mut self, target: Option<Target>) -> bool {
        match target {
            None => return self.month.selected.take().is_some(),
            Some(Target::Previous) => self.month.step(-1),
            Some(Target::Next) => self.month.step(1),
            Some(Target::Today) => self.month.show_today(),
            Some(Target::Day(row, column)) => {
                let date = self.month.shown().month_grid()[row][column];
                self.month.select(date);
                if matches!(self.focus, Some(Target::Day(..))) {
                    self.focus = self
                        .month
                        .shown()
                        .month_grid()
                        .iter()
                        .flatten()
                        .position(|day| *day == date)
                        .map(|index| Target::Day(index / COLUMNS, index % COLUMNS));
                }
            }
        }

        self.keep_focus_visible();

        true
    }
}

/// Rectangles of the popup body (the whole popup).
#[derive(Clone, Copy)]
pub struct Geometry {
    pub body: Rect,
    pub week_numbers: bool,
}

impl Geometry {
    pub fn time(&self) -> Rect {
        Rect::new(self.body.x + PAD, self.body.y + PAD, 190, 52)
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

    fn grid(&self) -> ViewportGrid {
        let gutter = if self.week_numbers { WEEK_COLUMN } else { 0 };
        let area = Rect::new(
            self.grid_x() + gutter,
            self.body.y + GRID_TOP,
            self.body.width - 2 * PAD - gutter,
            ROWS * ROW_HEIGHT,
        );

        ViewportGrid::in_rect(area)
            .columns(COLUMNS as i32)
            .row_height(ROW_HEIGHT)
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
        let cell = self.cell(0, column);
        Rect::new(cell.x, self.body.y + 128, cell.width, 20)
    }

    pub fn cell(&self, row: usize, column: usize) -> Rect {
        self.grid().cell(row * COLUMNS + column, 0)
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

        self.grid()
            .hit(x, y, 0, ROWS as usize * COLUMNS)
            .map(|index| Target::Day(index / COLUMNS, index % COLUMNS))
    }
}

impl crate::Screen {
    /// Handles a `wm_panel_v1` show request: the clock origin opens the calendar popup,
    /// the status origin toggles the dashboard.
    pub fn show(&mut self, origin: stilra_wlclient::panel_protocol::panel::wm_panel_v1::Origin) {
        use stilra_wlclient::panel_protocol::panel::wm_panel_v1::Origin;

        match origin {
            Origin::Clock => self.open_calendar(),
            Origin::Status => self.set_drawer(Some(crate::dashboard::drawer::View::Dashboard)),
            _ => {}
        }
    }

    /// Closes the calendar popup when open, else opens it.
    pub fn toggle_calendar(&mut self) {
        if self.after_drawer == Some(Detail::Calendar) {
            self.after_drawer = None;
            return;
        }

        if self.detail == Some(Detail::Calendar) {
            self.detail = None;
        } else {
            self.open_calendar();
        }
    }

    /// Starts a fresh calendar or reverses its dismissal without resetting the month.
    pub fn open_calendar(&mut self) {
        if self.detail != Some(Detail::Calendar)
            && self.after_drawer != Some(Detail::Calendar)
            && !self.calendar_surface()
        {
            self.calendar = Calendar::new(self.calendar.month.today);
        }

        if self.drawer.is_some() {
            self.close_drawer();
            self.after_drawer = Some(Detail::Calendar);
            return;
        }

        self.tip_hovered(None);
        self.detail = Some(Detail::Calendar);
    }
}

#[test]
fn adjacent_day_keeps_keyboard_focus_after_selection() {
    for cell in [Target::Day(0, 0), Target::Day(5, 6)] {
        let mut calendar = Calendar::new(Date {
            year: 2026,
            month: 1,
            day: 1,
        });
        calendar.focus = Some(cell);
        calendar.click(calendar.focus);
        let date = calendar.month.selected;
        assert!(calendar.month.away());
        calendar.month.set_today(date.unwrap());
        calendar.keep_focus_visible();
        assert!(!calendar.month.away());
        calendar.click(calendar.focus);
        assert_eq!(calendar.month.selected, date);
    }
}

#[test]
fn minute_ticks_preserve_the_selection_but_navigation_clears_it() {
    let last = Date {
        year: 2026,
        month: 12,
        day: 31,
    };
    let next = Date {
        year: 2027,
        month: 1,
        day: 1,
    };

    for action in [Target::Previous, Target::Next, Target::Today] {
        let mut calendar = Calendar::new(last);
        calendar.month.select(last);

        for today in [last, last, next, next] {
            calendar.month.set_today(today);
            assert_eq!(calendar.month.selected, Some(last));
            assert_eq!(calendar.month.shown().month, 12);
        }

        assert!(calendar.click(Some(action)));
        assert_eq!(calendar.month.selected, None);
        calendar.month.set_today(next);
        assert_eq!(calendar.month.selected, None);
    }
}
