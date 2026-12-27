//! Wayland connection, display events, surface coordinates and clipboard transport.
#![forbid(unsafe_code)]

mod private_display;
pub use private_display::connect_private_display;
mod client_wait;
pub mod clipboard;
pub mod data_transfer;
mod deadline;
mod error;
mod frame;
mod globals;
mod output;
pub mod scale;
mod size;
mod source;
pub use client_wait::{ClientWait, Wake};
pub use deadline::Deadline;
pub use error::Error;
pub use frame::{FrameClock, FrameTicket};
pub use globals::Globals;
pub use output::{Output, OutputHandler, OutputId, Outputs};
pub use scale::{Scale, ScaleHandler, Scaling, SurfaceScale};
pub use size::Size;
pub use source::Source;
pub use stilra_sys::{event::Poll, time::monotonic_ns};
