//! `wp_single_pixel_buffer_manager_v1`: a 1x1 premultiplied color as a `wl_buffer`.
//!
//! The buffer is an ordinary shm buffer over one page-sized memfd, so commit,
//! damage, release and the viewport resample (a solid fill when the client
//! sets a destination size) need no special cases anywhere else.
use super::*;
use single_pixel::wp_single_pixel_buffer_manager_v1 as manager;
use std::os::unix::fs::FileExt;
use std::sync::Arc;
use stilra_sys::memory::{Mapping, anonymous_file};
use wayland_protocols::wp::single_pixel_buffer::v1::server as single_pixel;

const PAGE: usize = 4096;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpSinglePixelBufferManagerV1, _>(1, ());
}

global!(manager::WpSinglePixelBufferManagerV1);

requests!(
    manager::WpSinglePixelBufferManagerV1,
    (),
    |_state, object, req, _data, init| {
        let manager::Request::CreateU32RgbaBuffer { id, r, g, b, a } = req else {
            return;
        };

        match pixel_buffer([r, g, b, a]) {
            Ok(buffer) => {
                init.init(id, buffer);
            }
            Err(_) => object.post_error(0u32, "cannot allocate the pixel"),
        }
    }
);

/// Argb8888 bytes of a premultiplied 32-bit rgba color: the high byte of each channel.
fn argb8888([r, g, b, a]: [u32; 4]) -> [u8; 4] {
    [b, g, r, a].map(|channel| (channel >> 24) as u8)
}

fn pixel_buffer(color: [u32; 4]) -> std::io::Result<Buffer> {
    let file = anonymous_file()?;
    file.set_len(PAGE as u64)?;
    file.write_all_at(&argb8888(color), 0)?;

    let map = Mapping::new(&file, PAGE)?;

    Ok(Buffer {
        file: Arc::new(file),
        uses: Default::default(),
        host_shareable: Default::default(),
        map: Arc::new(map),
        offset: 0,
        stride: 4,
        w: 1,
        h: 1,
        alpha: true,
        ten_bit: false,
    })
}
