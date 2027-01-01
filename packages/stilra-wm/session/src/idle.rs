//! Parts of idle tracking: the policy stages ([`stage`]), the darkness of the dim stage
//! ([`veil`]), whether the machine runs on battery ([`battery`]) and whether a
//! session-bus client inhibits idle ([`screensaver`]).

pub mod battery;
pub mod screensaver;
pub use wm_session_api::idle::{stage, veil};
