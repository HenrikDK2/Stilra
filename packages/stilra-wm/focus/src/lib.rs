//! Where surfaces sit on screen and which one takes input: subsurface and popup placement,
//! the drag icon, and the pointer hit test with modal blocking, over `State`.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod arrange_query;
pub mod drag_icon;
pub mod hit;
pub mod layout;
pub mod modal;
pub mod place;
pub mod popup_place;
