use crate::handlers::*;
use std::fs::File;
use std::sync::{Arc, Mutex};
use stilra_sys::memory::Mapping;
use stilra_sys::pool::Background;
use wm_core::layout::Rect;
pub struct Buffer {
    pub(crate) file: Arc<File>,
    pub(crate) host_shareable: std::sync::atomic::AtomicBool,
    pub(crate) uses: std::sync::atomic::AtomicUsize,
    pub map: Arc<Mapping>,
    pub offset: usize,
    pub stride: usize,
    pub w: i32,
    pub h: i32,
    pub alpha: bool,
    pub ten_bit: bool,
}

impl Buffer {
    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    #[expect(
        clippy::similar_names,
        reason = "quality backlog: distinguish local bindings"
    )]
    pub fn copy_damage(
        &self,
        rect: wm_core::layout::Rect,
        image_width: usize,
        new_image: bool,
        pixels: &mut [u8],
        solid_rows: &mut [Option<[u8; 4]>],
        scratch: &mut [u8],
    ) -> bool {
        let x = rect.x as usize * 4;
        let y = rect.y as usize;
        let width = rect.w as usize * 4;
        let rows = rect.h as usize;
        let stride = image_width * 4;
        let src = self.offset + y * self.stride + x;
        let dst = y * stride + x;

        if !self.alpha || (!new_image && solid_rows[y..y + rows].iter().all(Option::is_none)) {
            if !self
                .map
                .copy_rows(src, self.stride, &mut pixels[dst..], stride, width, rows)
            {
                return false;
            }

            if self.alpha && width == stride {
                for (row, solid) in pixels[dst..dst + rows * width]
                    .chunks_exact(width)
                    .zip(&mut solid_rows[y..y + rows])
                {
                    *solid = solid_color(row);
                }
            }

            return true;
        }

        let batch = scratch.len() / width;

        for first in (0..rows).step_by(batch) {
            let count = batch.min(rows - first);
            let block = &mut scratch[..count * width];

            if !self.map.copy_rows(
                src + first * self.stride,
                self.stride,
                block,
                width,
                width,
                count,
            ) {
                return false;
            }

            for (i, row) in block.chunks_exact(width).enumerate() {
                let index = y + first + i;
                let solid = &mut solid_rows[index];

                if let Some(color) = solid_color(row)
                    && (width == stride || *solid == Some(color))
                {
                    *solid = Some(color);
                    continue;
                }

                let dest = &mut pixels[index * stride..(index + 1) * stride];

                if let Some(old) = solid.take()
                    && width < stride
                {
                    dest.as_chunks_mut::<4>().0.fill(old);
                }

                dest[x..x + width].copy_from_slice(row);
            }
        }

        true
    }
}

impl Buffer {
    pub(crate) fn import(
        &self,
        image: crate::render::visibility::FrameImage,
        damage: Rect,
        frame: &mut [u8],
        output_width: i32,
        shadow: &mut [u8],
    ) -> bool {
        let source = self.offset + damage.y as usize * self.stride + damage.x as usize * 4;
        let rows = image.destinations(damage, frame, output_width, shadow);
        self.map
            .scatter_rows(&self.file, source, self.stride, damage.w as usize * 4, rows)
    }
}

fn solid_color(row: &[u8]) -> Option<[u8; 4]> {
    (row[4..] == row[..row.len() - 4]).then(|| *row.first_chunk::<4>().unwrap())
}

struct Pool {
    fd: Arc<File>,
    map: Arc<Mapping>,
    len: usize,
}
global!(wl_shm::WlShm, |_s, obj| {
    obj.format(wl_shm::Format::Argb8888);
    obj.format(wl_shm::Format::Xrgb8888);
    obj.format(wl_shm::Format::Xrgb2101010);
    obj.format(wl_shm::Format::Argb2101010);
});
requests!(wl_shm::WlShm, (), |_s, obj, req, _ud, init| {
    if let wl_shm::Request::CreatePool { id, fd, size } = req {
        let fd = Arc::new(File::from(fd));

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
            Err(error) => {
                stilra_log::warn!("shm", bytes = size, "Cannot map SHM pool: {error}");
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

                match Mapping::new(&p.fd, size as usize) {
                    Ok(map) => {
                        p.map = Arc::new(map);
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
                    stilra_log::warn!(
                        "shm",
                        width = width, height = height, offset = offset,
                        stride = stride, pool_bytes = p.len,
                        "Invalid SHM buffer bounds"
                    );
                    init.post_error(id, wl_shm::Error::InvalidStride, "invalid buffer bounds");
                    return;
                }

                init.init(
                    id,
                    Buffer {
                        file: p.fd.clone(),
                        uses: Default::default(),
                        host_shareable: Default::default(),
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
        _: &wl_buffer::WlBuffer,
        buffer: &Buffer,
    ) {
        state.shm_retirement.stage(buffer);
    }
}

/// Keep the final reference across dispatch so dropping an abandoned pool can
/// free its pages on the worker, even when destroy precedes a commit.
#[derive(Default)]
pub(crate) struct ShmRetirement {
    staged: Option<(Arc<Mapping>, Arc<File>)>,
    worker: Option<(Background<()>, Arc<()>)>,
}

impl ShmRetirement {
    fn stage(&mut self, buffer: &Buffer) {
        const MIN_BYTES: usize = 8 * 1024 * 1024;
        let busy = self
            .worker
            .as_ref()
            .is_some_and(|(_, active)| Arc::strong_count(active) > 1);
        if !busy
            && self.staged.is_none()
            && buffer.stride * buffer.h as usize >= MIN_BYTES
            && Arc::strong_count(&buffer.map) == 1
            && Arc::strong_count(&buffer.file) == 1
        {
            self.staged = Some((buffer.map.clone(), buffer.file.clone()));
        }
    }

    pub(crate) fn submit(&mut self) {
        let Some(backing) = self.staged.take() else {
            return;
        };

        if self.worker.is_none() {
            let Ok(worker) = Background::new("shm-release") else {
                return;
            };

            self.worker = Some((worker, Arc::default()));
        }

        if let Some((worker, active)) = &self.worker {
            // Reclaim has no result to publish. Drain completions when there
            // is more memory to release, without waking an idle compositor.
            worker.finished(&mut Vec::new());
            let active = active.clone();
            worker.spawn(move || {
                drop(backing);
                drop(active);
            });
        }
    }
}
