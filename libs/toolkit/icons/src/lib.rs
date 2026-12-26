//! App icons from freedesktop icon themes, shared by every component that shows them.
//!
//! Drawing only reads the cache. A miss queues a request; the caller advances the oldest
//! queued icon by one bounded step per idle turn (no threads, no blocking IO on the draw
//! path, no long stalls) and then repaints what shows it.

#![forbid(unsafe_code)]

pub use stilra_icons_themes::*;
