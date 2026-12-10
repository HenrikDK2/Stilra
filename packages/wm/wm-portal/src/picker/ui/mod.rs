//! Picker input events and the painter bundle (pixels, text cache, theme).
use stilra_ui::text::Style;

pub mod input;
pub mod painter;

/// Small caption text.
pub const SMALL: Style = Style::new(12, 500);
