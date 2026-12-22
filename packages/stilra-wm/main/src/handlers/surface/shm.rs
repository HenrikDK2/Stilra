//! `wl_shm`: pools and their buffers. The pixels are read in `wm_buffer::shm`.
use crate::handlers::*;
use wm_buffer::shm::Buffer;

mod pool;
pub(crate) mod warm;

impl Dispatch<wl_buffer::WlBuffer, Buffer> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Request,
        _: &Buffer,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        resource: &wl_buffer::WlBuffer,
        buffer: &Buffer,
    ) {
        state.forget_shm_import(&resource.id());
        state.shm.retirement.stage(buffer);
    }
}
