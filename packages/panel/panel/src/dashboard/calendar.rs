//! Calendar popup state and geometry. Painting lives in `paint/calendar.rs`.

use panel_system::{Date, MonthSelection};
use stilra_ui::{
    Rect, ViewportGrid,
    interact::{PointerFeedback, PointerHit},
};

/// Popup size.
pub const SIZE: (i32, i32) = (304, 340);
const PAD: i32 = 14;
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

/// Shown month, selected day and hover of the calendar popup. Reset on every open.
#[derive(Clone, Copy)]
pub struct Calendar {
    pub month: MonthSelection,
    /// Show the ISO week column; copied from the config at every paint.
    pub week_numbers: bool,
    pub pointer: PointerFeedback<Target>,
}

impl Calendar {
    pub fn new(today: Date) -> Self {
        Self {
            month: MonthSelection::new(today),
            week_numbers: false,
            pointer: PointerFeedback::default(),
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
                self.month
                    .select(self.month.shown().month_grid()[row][column]);
            }
        }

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
    pub fn show(&mut self, origin: stilra_panel_protocol::panel::wm_panel_v1::Origin) {
        use stilra_panel_protocol::panel::wm_panel_v1::Origin;

        match origin {
            Origin::Clock => self.open_calendar(),
            Origin::Status => self.set_drawer(Some(crate::drawer::View::Dashboard)),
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
        self.calendar = crate::calendar::Calendar::new(self.calendar.month.today);
        self.detail = Some(crate::popup::Detail::Calendar);
    }
}
