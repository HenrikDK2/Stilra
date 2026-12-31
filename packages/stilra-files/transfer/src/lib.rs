//! Low-level file transfer primitives: direct copy/move, staging, batch cache, clipboard, and trash primitives.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

pub mod batch_cache;
pub mod direct;
pub mod item;
pub mod progress;
pub mod relocate;
pub mod terminal;
pub mod trash;

pub use batch_cache::BatchCache;
pub use item::Item;
pub use progress::Progress;
pub use relocate::relocate;

#[inline]
pub fn checkpoint(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
    } else {
        Ok(())
    }
}
