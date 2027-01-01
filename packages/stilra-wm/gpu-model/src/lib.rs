//! What the GPU renderer keeps between frames that needs neither the renderer nor the
//! compositor state: the shm buffers a frame copies from and their udmabuf imports,
//! the panel partition scratch and the simulated-work counters.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod banner;
pub mod blur;
pub mod dmabuf;
pub mod holds;
pub mod luts;
pub mod native;
pub mod overview;
pub mod panel;
pub mod propagation;
pub mod retention;
pub mod sim;
pub mod sprite;
