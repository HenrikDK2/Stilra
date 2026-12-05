//! Widget building blocks. Each is a small value built from a rectangle and
//! its data, then painted with a [`Brush`] and the interaction [`State`] it
//! is in. They hold no state of their own: hover, press and focus live in
//! [`Interact`](crate::interact::Interact) and [`Focus`](crate::interact::Focus).
//!
//! ```
//! use stilra_ui::{Brush, Look, Painter, Rect, Shapes, Text, interact::State};
//! use stilra_ui::widgets::{Button, Toggle};
//!
//! let look = Look::parse("");
//! let mut text = Text::from_look(&look);
//! let mut shapes = Shapes::default();
//! let mut pixels = vec![0; 200 * 100];
//! let mut painter = Painter::new(&mut pixels, (200, 100), 1, &mut shapes);
//! let mut brush = Brush::new(&mut painter, &mut text, &look.theme);
//!
//! let hovered = State { hover: true, ..State::default() };
//! Button::new(Rect::new(8, 8, 96, 32), "Share").primary().paint(&mut brush, hovered);
//! Toggle::new(Rect::new(8, 56, 36, 20), true).paint(&mut brush, State::default());
//! ```

mod brush;
mod button;
mod choice;
mod confirm;
mod dialog;
mod icon_button;
mod indicator;
mod menu;
pub use menu::{Menu, MenuAction, MenuItem};
mod password;
mod row;
mod slider;
#[cfg(feature = "timed")]
mod timed_indicator;
mod toggle;

pub use brush::Brush;
pub use button::{BUTTON, Button, Kind};
pub use choice::{Segmented, Tab, segments};
pub use confirm::{ConfirmDialog, Decision};
pub use dialog::{DialogCard, progress_bar};
pub use icon_button::IconButton;
pub use indicator::Indicator;
pub use password::{PasswordField, Secret};
pub use row::Row;
pub use slider::Slider;
#[cfg(feature = "timed")]
pub use timed_indicator::TimedIndicator;
pub use toggle::Toggle;
