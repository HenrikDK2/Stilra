//! Where the pointer is and which client surface it is over.

use wayland_server::protocol::wl_surface::WlSurface;

#[derive(Default)]
pub struct Hover {
    /// Canvas position in output pixels.
    pub position: (f64, f64),
    /// Client surface under the pointer.
    pub(crate) over: Option<WlSurface>,
}
