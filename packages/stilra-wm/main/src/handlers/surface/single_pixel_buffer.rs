//! `wp_single_pixel_buffer_manager_v1`: a 1x1 premultiplied color as a `wl_buffer`.
use crate::handlers::*;
use single_pixel::wp_single_pixel_buffer_manager_v1 as manager;
use wayland_protocols::wp::single_pixel_buffer::v1::server as single_pixel;

/// Inline premultiplied BGRA, independent of SHM and its pool lifetime.
pub(crate) struct SolidPixel(pub(crate) [u8; 4]);

requests!(
    wl_buffer::WlBuffer,
    SolidPixel,
    |_state, _object, _request, _pixel, _init| {}
);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpSinglePixelBufferManagerV1, _>(1, ());
}

global!(manager::WpSinglePixelBufferManagerV1);

requests!(
    manager::WpSinglePixelBufferManagerV1,
    (),
    |_state, _object, req, _data, init| {
        let manager::Request::CreateU32RgbaBuffer { id, r, g, b, a } = req else {
            return;
        };

        init.init(id, SolidPixel(argb8888([r, g, b, a])));
    }
);

/// Argb8888 bytes of a premultiplied 32-bit rgba color: the high byte of each channel.
fn argb8888([r, g, b, a]: [u32; 4]) -> [u8; 4] {
    [b, g, r, a].map(|channel| (channel >> 24) as u8)
}
