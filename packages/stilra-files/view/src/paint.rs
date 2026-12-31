//! Status footer and scroll-copy paint helpers.

pub mod footer;
pub mod scroll;

pub use footer::{DEVICE_FOOTER_TEXT, StatusLine, paint_status};
pub use scroll::{PaintOutcome, ScrollPaint};
