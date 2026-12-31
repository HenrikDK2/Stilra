//! Zero-cost borrowed paint context for dashboard, card, calendar, and live popover painting.
use panel_dashboard::{Indicator, ServiceView};
use stilra_app::ClockReading;
use stilra_ui::{Painter, Rect, Text, Theme};

/// Static zero-cost hook for painting notification app icons without depending on `stilra-icons`.
pub trait AppIconPainter {
    fn paint_app_icon(&mut self, painter: &mut Painter, app: &str, area: Rect, size: i32);
}

/// Borrowed resources needed to paint dashboard surfaces without depending on `Content`.
pub struct PaintContext<'a, I: AppIconPainter> {
    pub services: ServiceView<'a>,
    pub indicators: [Option<Indicator>; 10],
    pub theme: &'a Theme,
    pub text: &'a mut Text,
    pub icons: I,
    pub clock: &'a ClockReading,
    pub clock12: bool,
}

/// Formats the display hour slice according to 12-hour vs 24-hour clock configuration.
#[inline]
pub fn clock_hour(clock: &ClockReading, clock12: bool) -> &str {
    if clock12 {
        &clock.hour12
    } else {
        &clock.hour24
    }
}
