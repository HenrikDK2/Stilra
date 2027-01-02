use crate::user_data::Data;
use std::fs::File;
use std::sync::{Arc, Mutex};
use stilra_sys::memory::Mapping;
use wayland_server::protocol::{wl_shm, wl_shm_pool};
use wayland_server::{Resource, WEnum};
use wm_buffer::shm::{Buffer, budget};

struct Pool {
    fd: Arc<File>,
    map: Arc<Mapping>,
    len: usize,
    /// Charges the fd; buffers hold it too, so it outlives the pool object.
    fd_lease: Arc<budget::FdLease>,
    /// Charges the current mapping; buffers hold their own generation.
    map_lease: Option<Arc<budget::MapLease>>,
}

unbound!(std::sync::Mutex<Pool>);
global!(wl_shm::WlShm, |_s, obj| {
    obj.format(wl_shm::Format::Argb8888);
    obj.format(wl_shm::Format::Xrgb8888);
    obj.format(wl_shm::Format::Xrgb2101010);
    obj.format(wl_shm::Format::Argb2101010);
});
requests!(wl_shm::WlShm, Data<()>, |s, obj, req, _ud, init| {
    if let wl_shm::Request::CreatePool { id, fd, size } = req {
        let fd = Arc::new(File::from(fd));

        if size <= 0 {
            obj.post_error(wl_shm::Error::InvalidFd, "invalid pool size");
            return;
        }

        // Pipes, FUSE and network files can block page faults on another process.
        if !stilra_sys::memory::mappable_pool_file(&fd) {
            obj.post_error(
                wl_shm::Error::InvalidFd,
                "pool fd must be a local file or memfd",
            );
            return;
        }

        let Some(client) = obj.client().map(|client| client.id()) else {
            return;
        };

        let shared = obj
            .client()
            .is_some_and(|client| client.get_data::<wm_seat_model::peer::Peer>().is_some());
        let quota = if shared { budget::SHARED_QUOTA } else { 1 };

        let Some((fd_lease, map_lease)) = budget::BUDGET
            .pool(&client, quota)
            .and_then(|lease| Some((lease.clone(), lease.map(size as usize)?)))
        else {
            obj.post_error(wl_shm::Error::InvalidFd, "too many or too large pools");
            return;
        };

        // PERF: Validate fd/size eagerly per Wayland spec, but defer `mmap()` until
        // the first CPU read so zero-copy `udmabuf` clients incur 0 B of WM SHM PSS.
        match Mapping::lazy(fd.clone(), size as usize) {
            Ok(map) => {
                use std::os::unix::fs::MetadataExt;

                if let (Ok(meta), Some(pid)) = (
                    fd.metadata(),
                    obj.client()
                        .and_then(|client| client.get_data::<wm_capture::policy::Origin>()?.pid),
                ) {
                    stilra_sys::vma::pool_owner(meta.ino(), pid);
                }

                let map = Arc::new(map);
                s.shm.warm.track(&map);
                init.init(
                    id,
                    Data(Mutex::new(Pool {
                        fd,
                        map,
                        len: size as usize,
                        fd_lease,
                        map_lease: Some(map_lease),
                    })),
                );
            }
            Err(error) => {
                stilra_log::warn!("shm", bytes = size, "Cannot map SHM pool: {error}");
                obj.post_error(wl_shm::Error::InvalidFd, "cannot map pool");
            }
        }
    }
});
requests!(
    wl_shm_pool::WlShmPool,
    Data<Mutex<Pool>>,
    |s, obj, req, ud, init| {
        let mut p = ud.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

        match req {
            wl_shm_pool::Request::Resize { size } => {
                if size <= 0 || (size as usize) < p.len {
                    obj.post_error(wl_shm::Error::InvalidFd, "invalid pool resize");
                    return;
                }

                // Resizing to the current size changes nothing; only shrinking is an error.
                if size as usize == p.len {
                    return;
                }

                // Release the old mapping's charge first (buffers still holding it keep
                // it charged), so growing a large pool does not count it twice. A failure
                // below is a protocol error that ends the client anyway.
                drop(p.map_lease.take());

                let Some(map_lease) = p.fd_lease.map(size as usize) else {
                    obj.post_error(wl_shm::Error::InvalidFd, "pool exceeds the mapping cap");
                    return;
                };

                // PERF: Keep resized pools lazily mapped until first CPU read.
                match Mapping::lazy(p.fd.clone(), size as usize) {
                    Ok(map) => {
                        p.map = Arc::new(map);
                        s.shm.warm.track(&p.map);
                        p.map_lease = Some(map_lease);
                        p.len = size as usize;
                    }
                    Err(error) => {
                        stilra_log::warn!(
                            "shm",
                            old_bytes = p.len,
                            new_bytes = size,
                            "Cannot resize SHM pool: {error}"
                        );
                        obj.post_error(wl_shm::Error::InvalidFd, "cannot grow pool");
                    }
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
                    WEnum::Value(
                        wl_shm::Format::Argb8888
                            | wl_shm::Format::Xrgb8888
                            | wl_shm::Format::Argb2101010
                            | wl_shm::Format::Xrgb2101010
                    )
                ) {
                    obj.post_error(wl_shm::Error::InvalidFormat, "unsupported format");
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
                    stilra_log::warn!(
                        "shm",
                        width = width,
                        height = height,
                        offset = offset,
                        stride = stride,
                        pool_bytes = p.len,
                        "Invalid SHM buffer bounds"
                    );
                    obj.post_error(wl_shm::Error::InvalidStride, "invalid buffer bounds");
                    return;
                }

                let Some(lease) = p.map_lease.as_ref().and_then(|lease| lease.buffer()) else {
                    obj.post_error(wl_shm::Error::InvalidFd, "too many buffers");
                    return;
                };

                init.init(
                    id,
                    Buffer {
                        lease,
                        file: p.fd.clone(),
                        uses: Default::default(),
                        map: p.map.clone(),
                        offset: offset as usize,
                        stride: stride as usize,
                        w: width,
                        h: height,
                        alpha: matches!(
                            format,
                            WEnum::Value(wl_shm::Format::Argb8888 | wl_shm::Format::Argb2101010)
                        ),
                        ten_bit: matches!(
                            format,
                            WEnum::Value(wl_shm::Format::Xrgb2101010 | wl_shm::Format::Argb2101010)
                        ),
                    },
                );
            }
            _ => {}
        }
    }
);
