//! What idle tracking asks of the machine: whether it runs on battery ([`battery`]) and
//! whether a session-bus client inhibits idle ([`screensaver`]).

pub mod battery;
pub mod screensaver;
