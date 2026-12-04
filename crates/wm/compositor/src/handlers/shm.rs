use super::*;
use std::fs::File;
use std::sync::{Arc, Mutex};
use wm_sys::memory::Mapping;
pub struct Buffer {
    pub map: Arc<Mapping>,
    pub offset: usize,
    pub stride: usize,
    pub w: i32,
    pub h: i32,
    pub alpha: bool,
}
struct Pool {
    fd: File,
    map: Arc<Mapping>,
    len: usize,
}
global!(wl_shm::WlShm, |_s, obj| {
    obj.format(wl_shm::Format::Argb8888);
    obj.format(wl_shm::Format::Xrgb8888);
});
requests!(wl_shm::WlShm, (), |_s, obj, req, _ud, init| {
    if let wl_shm::Request::CreatePool { id, fd, size } = req {
        let fd = File::from(fd);
        if size <= 0 {
            init.post_error(id, wl_shm::Error::InvalidFd, "invalid pool size");
            return;
        }
        match Mapping::new(&fd, size as usize) {
            Ok(map) => {
                init.init(
                    id,
                    Mutex::new(Pool {
                        fd,
                        map: Arc::new(map),
                        len: size as usize,
                    }),
                );
            }
            Err(_) => {
                init.post_error(id, wl_shm::Error::InvalidFd, "cannot map pool");
            }
        }
    }
    let _ = obj;
});
requests!(
    wl_shm_pool::WlShmPool,
    Mutex<Pool>,
    |_s, obj, req, ud, init| {
        let mut p = ud.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match req {
            wl_shm_pool::Request::Resize { size } => {
                if size <= 0 || size as usize <= p.len {
                    obj.post_error(wl_shm::Error::InvalidFd, "invalid pool resize");
                    return;
                }
                if let Ok(map) = Mapping::new(&p.fd, size as usize) {
                    p.map = Arc::new(map);
                    p.len = size as usize
                } else {
                    obj.post_error(wl_shm::Error::InvalidFd, "cannot grow pool")
                }
            }
            wl_shm_pool::Request::CreateBuffer {
                id,
                offset,
                width,
                height,
                stride,
                format,
            } => {
                if !matches!(
                    format,
                    WEnum::Value(wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888)
                ) {
                    init.post_error(id, wl_shm::Error::InvalidFormat, "unsupported format");
                    return;
                }
                if offset < 0
                    || width <= 0
                    || height <= 0
                    || i64::from(stride) < i64::from(width) * 4
                    || i64::from(offset)
                        + i64::from(stride) * i64::from(height - 1)
                        + i64::from(width) * 4
                        > p.len as i64
                {
                    init.post_error(id, wl_shm::Error::InvalidStride, "invalid buffer bounds");
                    return;
                }
                init.init(
                    id,
                    Buffer {
                        map: p.map.clone(),
                        offset: offset as usize,
                        stride: stride as usize,
                        w: width,
                        h: height,
                        alpha: format == WEnum::Value(wl_shm::Format::Argb8888),
                    },
                );
            }
            _ => {}
        }
    }
);
requests!(wl_buffer::WlBuffer, Buffer, |_s, _obj, _req, _ud, _init| {});
