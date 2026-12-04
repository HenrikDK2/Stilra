use super::*;
use crate::render::direct::DirectPresent;
use std::sync::Mutex;

fn pool_size(b: &crate::handlers::Buffer) -> usize {
    b.offset + (b.h as usize - 1) * b.stride + b.w as usize * 4
}

pub(super) fn present_path(b: &crate::handlers::Buffer) -> crate::render::direct::PresentPath {
    use crate::render::direct::PresentPath;
    use std::sync::atomic::Ordering;
    if b.host_shareable.load(Ordering::Relaxed) {
        return PresentPath::Direct;
    }
    if !b.ten_bit && wm_sys::memory::shareable_pool(&b.file, pool_size(b)) {
        b.host_shareable.store(true, Ordering::Relaxed);
        PresentPath::Direct
    } else {
        PresentPath::Compose
    }
}

pub(super) fn shared_buffer(
    shm: &wl_shm::WlShm,
    q: &QueueHandle<State>,
    frame: &DirectPresent,
) -> wl_buffer::WlBuffer {
    let b = frame.buffer();
    let pool = shm.create_pool(b.file.as_fd(), pool_size(b) as i32, q, ());
    let buffer = pool.create_buffer(
        b.offset as i32,
        b.w,
        b.h,
        b.stride as i32,
        wl_shm::Format::Xrgb8888,
        q,
        Mutex::new(Some(frame.clone())),
    );
    pool.destroy();
    buffer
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
