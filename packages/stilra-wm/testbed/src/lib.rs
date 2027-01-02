//! A bare compositor `State` for the unit tests of the crates below `stilra-wm`: no protocol
//! globals, and test clients on socket pairs for tests that need real `wl_buffer` and
//! `wl_surface` resources. A dev-dependency only.

mod scene;
mod surface;

pub mod vulkan;
pub use scene::{Scene, cursor_state};
pub use surface::SurfaceData;
