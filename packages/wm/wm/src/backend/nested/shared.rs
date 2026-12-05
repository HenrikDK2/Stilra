use super::*;
use crate::render::direct::DirectPresent;
use std::sync::Mutex;

pub(super) fn damage_host_buffer(surface: &wl_surface::WlSurface, rect: wm_core::layout::Rect) {
    if surface.version() >= 4 {
        surface.damage_buffer(rect.x, rect.y, rect.w, rect.h);
    }
}

pub(super) fn place_transform(
    surface: &wl_surface::WlSurface,
    applied: &mut stilra_scale::Transform,
    transform: stilra_scale::Transform,
) {
    if *applied != transform && surface.version() >= 2 {
        surface.set_buffer_transform(
            wayland_client::protocol::wl_output::Transform::try_from(transform as u32).unwrap(),
        );
        *applied = transform;
    }
}

fn pool_size(buffer: &crate::handlers::Buffer) -> usize {
    buffer.offset + (buffer.h as usize - 1) * buffer.stride + buffer.w as usize * 4
}

pub(super) fn present_path(buffer: &crate::handlers::Buffer) -> crate::render::direct::PresentPath {
    use crate::render::direct::PresentPath;
    use std::sync::atomic::Ordering;

    if buffer.host_shareable.load(Ordering::Relaxed) {
        return PresentPath::Direct;
    }

    if !buffer.ten_bit && stilra_sys::memory::shareable_pool(&buffer.file, pool_size(buffer)) {
        buffer.host_shareable.store(true, Ordering::Relaxed);
        PresentPath::Direct
    } else {
        PresentPath::Compose
    }
}

/// Every buffer composes into the frame: the software cursor needs it.
pub(super) fn compose_only(_: &crate::handlers::Buffer) -> crate::render::direct::PresentPath {
    crate::render::direct::PresentPath::Compose
}

pub(super) fn shared_buffer(
    shm: &wl_shm::WlShm,
    queue: &QueueHandle<State>,
    frame: &DirectPresent,
) -> wl_buffer::WlBuffer {
    let buffer = frame.shm();
    let pool = shm.create_pool(buffer.file.as_fd(), pool_size(buffer) as i32, queue, ());
    let host_buffer = pool.create_buffer(
        buffer.offset as i32,
        buffer.w,
        buffer.h,
        buffer.stride as i32,
        wl_shm::Format::Xrgb8888,
        queue,
        Mutex::new(Some(frame.clone())),
    );
    pool.destroy();
    host_buffer
}

impl Dispatch<wl_buffer::WlBuffer, Mutex<Option<DirectPresent>>> for State {
    fn event(
        _: &mut Self,
        obj: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        data: &Mutex<Option<DirectPresent>>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        obj.destroy();
        data.lock().unwrap().take();
    }
}
