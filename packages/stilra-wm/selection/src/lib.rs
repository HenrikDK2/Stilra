//! The clipboard and primary selections: data control, data sources and offers, and their
//! upkeep, and the offers of a drag. Driving drag and drop stays with the compositor.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#[macro_use]
extern crate wm_dispatch_base;

mod user_data {
    // Public so the compositor's drag and drop can create and read data sources.
    wm_dispatch_base::user_data!(pub);
}
pub use user_data::Data;

pub mod clipboard;
pub mod data_control;
pub mod dnd_contract;
pub mod dnd_offer;
pub mod ext_data_control;
pub mod primary_selection;
pub mod upkeep;
pub mod wlr_data_control;

/// Locks `mutex`; a panic elsewhere leaves values that are still whole.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
