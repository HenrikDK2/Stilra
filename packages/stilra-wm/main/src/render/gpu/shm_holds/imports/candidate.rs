//! What a first import of a client's shm buffer would pin.
use super::{Imports, worth_holding};
use crate::handlers::Buffer;
use stilra_sys_dmabuf::shm_dmabuf::Layout;
use wayland_server::Resource;
use wayland_server::backend::ClientId;
use wayland_server::protocol::wl_buffer::WlBuffer;

impl<S: Clone> Imports<S> {
    /// What a first import of shm buffer `resource` would pin and for whom; None for
    /// buffers never held. No system call.
    pub(super) fn candidate(resource: &WlBuffer) -> Option<(&Buffer, Layout, ClientId)> {
        let buffer = resource.data::<Buffer>()?;
        let layout = Layout {
            offset: buffer.offset as u64,
            stride: buffer.stride as u64,
            width: u32::try_from(buffer.w).ok()?,
            height: u32::try_from(buffer.h).ok()?,
        };

        if !worth_holding(buffer.ten_bit, layout.width, layout.height) {
            return None;
        }

        Some((buffer, layout, resource.client()?.id()))
    }
}
