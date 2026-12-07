//! Makes the `wl_buffer` of each bench slot: a range of the shm pool, a udmabuf over
//! that range, or a GPU device image (`WM_BENCH_BUFFER=shm|udmabuf|gpu`).
use crate::{Result, gpu, surface::Surface, udmabuf};
use std::{
    fs::File,
    os::fd::{AsFd, OwnedFd},
};

use wayland_client::{
    QueueHandle,
    protocol::{wl_buffer, wl_shm, wl_shm_pool},
};

use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;

/// Where slot pixels live and how the compositor receives them.
enum Exporter<'a> {
    Shm,
    Udmabuf(&'a ZwpLinuxDmabufV1, udmabuf::Exporter),
    Gpu(&'a ZwpLinuxDmabufV1, gpu::Exporter),
}

/// Creates slot buffers over `file`, which holds the slots back to back.
pub(crate) struct SlotBuffers<'a> {
    file: &'a File,
    pool: wl_shm_pool::WlShmPool,
    layout: udmabuf::Layout,
    exporter: Exporter<'a>,
    queue_handle: &'a QueueHandle<Surface>,
}

impl<'a> SlotBuffers<'a> {
    /// Sizes `file` for `slots` buffers of `layout`; a `dmabuf` manager selects
    /// udmabuf or GPU buffers, as the environment requests.
    pub(crate) fn new(
        shm: &wl_shm::WlShm,
        file: &'a File,
        layout: udmabuf::Layout,
        slots: i32,
        dmabuf: Option<&'a ZwpLinuxDmabufV1>,
        queue_handle: &'a QueueHandle<Surface>,
    ) -> Result<Self> {
        let buffer_bytes = layout.stride * layout.height;
        file.set_len((buffer_bytes * slots) as u64)?;
        let pool = shm.create_pool(file.as_fd(), buffer_bytes * slots, queue_handle, ());

        let exporter = match dmabuf {
            Some(manager) if gpu::requested() => Exporter::Gpu(manager, gpu::Exporter::new()?),
            Some(manager) => {
                Exporter::Udmabuf(manager, udmabuf::Exporter::new(file, buffer_bytes)?)
            }
            None => Exporter::Shm,
        };

        Ok(Self {
            file,
            pool,
            layout,
            exporter,
            queue_handle,
        })
    }

    /// True for device images and static Y'CbCr images: they are filled once, and
    /// frames only reattach them, like a game's swapchain images after rendering.
    pub(crate) fn fixed(&self) -> bool {
        matches!(self.exporter, Exporter::Gpu(..)) || udmabuf::yuv_requested()
    }

    /// The buffer of slot `index`, whose pixels `file` holds; GPU images copy
    /// `initial`, the slot's first frame in `file` layout.
    pub(crate) fn buffer(&self, index: i32, initial: &[u8]) -> Result<Slot> {
        let layout = self.layout;
        let offset = index * layout.stride * layout.height;

        let buffer = match &self.exporter {
            Exporter::Gpu(manager, exporter) => {
                let image = if gpu::renders() {
                    exporter.render_image(index, layout)?
                } else {
                    exporter.image(&packed(initial, layout), layout)?
                };
                let buffer = image.buffer(manager, self.queue_handle)?;
                let reimport = std::env::var("WM_BENCH_GPU_REIMPORT").as_deref() == Ok("1");
                return Ok(Slot {
                    buffer,
                    busy: false,
                    image: (reimport || gpu::renders()).then_some(image),
                    rendered: gpu::renders(),
                    reimport: reimport.then(|| (*manager).clone()),
                });
            }
            Exporter::Udmabuf(manager, exporter) if udmabuf::yuv_requested() => {
                exporter.nv12_buffer(manager, self.file, offset, layout, self.queue_handle)?
            }
            Exporter::Udmabuf(manager, exporter) => {
                exporter.buffer(manager, self.file, offset, layout, self.queue_handle)?
            }
            Exporter::Shm => self.pool.create_buffer(
                offset,
                layout.width,
                layout.height,
                layout.stride,
                shm_format(layout.alpha),
                self.queue_handle,
                (),
            ),
        };

        Ok(Slot {
            buffer,
            busy: false,
            image: None,
            rendered: false,
            reimport: None,
        })
    }
}

/// A slot attached for commit, with the producer's fence for GPU-rendered content.
pub(crate) struct AttachedFrame {
    pub(crate) render_fence: Option<OwnedFd>,
}

/// One buffer slot, reusable only after the compositor releases it.
pub(crate) struct Slot {
    pub(crate) buffer: wl_buffer::WlBuffer,
    pub(crate) busy: bool,
    pub(crate) rendered: bool,
    image: Option<gpu::Image>,
    reimport: Option<ZwpLinuxDmabufV1>,
}

impl Slot {
    /// Exercise a new compositor import over the slot's existing device storage.
    pub(crate) fn refresh(&mut self, queue: &QueueHandle<Surface>) -> Result<Option<OwnedFd>> {
        let Some(image) = &mut self.image else {
            return Ok(None);
        };

        if let Some(manager) = &self.reimport {
            self.buffer.destroy();
            self.buffer = image.buffer(manager, queue)?;
        }

        image.draw()
    }
}

impl Drop for SlotBuffers<'_> {
    fn drop(&mut self) {
        self.pool.destroy();
    }
}

fn shm_format(alpha: bool) -> wl_shm::Format {
    if alpha {
        wl_shm::Format::Argb8888
    } else {
        wl_shm::Format::Xrgb8888
    }
}

/// `frame` rows of `layout.stride` bytes repacked to tightly packed rows. An empty
/// frame stands for zero-filled shm, black.
fn packed(frame: &[u8], layout: udmabuf::Layout) -> Vec<u8> {
    let row = layout.width as usize * 4;

    if frame.is_empty() {
        return vec![0; row * layout.height as usize];
    }

    frame
        .chunks(layout.stride as usize)
        .take(layout.height as usize)
        .flat_map(|line| &line[..row])
        .copied()
        .collect()
}
