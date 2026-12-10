use super::Brush;
use crate::{Rect, text::Style};

/// Large time over a date line, for surfaces drawn over a wallpaper. The caller formats both
/// strings.
///
/// ```text
/// use stilra_ui::{Rect, widgets::Clock};
/// let time = Rect::new(0, 95, 800, 66);
/// let date = Rect::new(0, 163, 800, 24);
/// let clock = Clock::new("12:45", "Thursday, 10 December", time, date);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Clock<'a> {
    time: &'a str,
    date: &'a str,
    time_area: Rect,
    date_area: Rect,
    sizes: (i32, i32),
}

impl<'a> Clock<'a> {
    pub fn new(time: &'a str, date: &'a str, time_area: Rect, date_area: Rect) -> Self {
        Self {
            time,
            date,
            time_area,
            date_area,
            sizes: (57, 17),
        }
    }

    /// Font sizes of the time and the date.
    pub fn sizes(mut self, time: i32, date: i32) -> Self {
        self.sizes = (time, date);
        self
    }

    pub fn paint(self, brush: &mut Brush) {
        let theme = brush.theme;
        let (time, date) = self.sizes;
        brush.caption(self.time, Style::mono(time), self.time_area, theme.text1);
        brush.caption(
            self.date,
            Style::new(date, 500),
            self.date_area,
            theme.text2,
        );
    }
}
