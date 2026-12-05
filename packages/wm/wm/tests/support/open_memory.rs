//! Buffer memory for the open animation client: shm, udmabuf or device images.
use super::*;
use std::os::unix::fs::{FileExt, MetadataExt};
use stilra_sys::dmabuf::Udmabuf;
use stilra_sys::memory::OutputMemory;
use stilra_sys::vk::{
    Device, Format,
    external::producer::{Content, export_image},
};

use wayland_client::globals::GlobalList;
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as manager,
};

const TOP: u8 = 100;
const BOTTOM: u8 = 200;
const STRIDE: i32 = 320 * 4;
const BYTES: usize = STRIDE as usize * 240;
const XR24: u32 = u32::from_le_bytes(*b"XR24");

/// A client buffer and the memory it keeps alive.
pub(super) type Made = (wl_buffer::WlBuffer, Box<dyn std::any::Any>);

/// Where a window's buffers live.
pub(super) enum Memory {
    Shm(wl_shm::WlShm),
    Dma(manager::ZwpLinuxDmabufV1),
    /// Device images wm cannot map, like a GL client's.
    Gpu(
        manager::ZwpLinuxDmabufV1,
        std::rc::Rc<Device>,
        stilra_sys::vk::Modifier,
    ),
}

/// The split-gray pattern, `height` rows tall, in `STRIDE`-long rows.
fn pattern(height: i32) -> Vec<u8> {
    let row = |gray| [gray, gray, gray, 255].repeat(STRIDE as usize / 4);

    (0..240)
        .flat_map(|y| row(if y < height / 2 { TOP } else { BOTTOM }))
        .collect()
}

impl Memory {
    /// Memory of kind `shm`, `dma` or `gpu`.
    pub(super) fn open(
        kind: &str,
        globals: &GlobalList,
        handle: &QueueHandle<Window>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let memory = match kind {
            "shm" => Memory::Shm(globals.bind(handle, 1..=1, ())?),
            "dma" => Memory::Dma(globals.bind(handle, 4..=4, ())?),
            "gpu" => {
                // `WM_COPY_FLOW_NODE` selects lavapipe, like the dma-gpu client.
                let node = if std::env::var_os("WM_COPY_FLOW_NODE").is_some() {
                    0
                } else {
                    std::fs::metadata("/dev/dri/renderD128")?.rdev()
                };
                let device = std::rc::Rc::new(Device::open(node)?);
                let modifier = device
                    .modifiers(Format::AR24)?
                    .into_iter()
                    .find(|modifier| modifier.value == 0)
                    .ok_or("missing LINEAR")?;

                Memory::Gpu(globals.bind(handle, 4..=4, ())?, device, modifier)
            }
            _ => return Err("expected shm, dma or gpu".into()),
        };

        Ok(memory)
    }

    /// A `width` x `height` buffer with the two-gray pattern.
    pub(super) fn buffer(
        &self,
        (width, height): (i32, i32),
        handle: &QueueHandle<Window>,
    ) -> Result<Made, Box<dyn std::error::Error>> {
        let pixels = pattern(height);

        match self {
            Memory::Shm(shm) => {
                let file = harness::shm_file(BYTES)?;
                file.write_all_at(&pixels, 0)?;

                let pool = shm.create_pool(file.as_fd(), BYTES as i32, handle, ());
                let format = wl_shm::Format::Argb8888;
                let buffer = pool.create_buffer(0, width, height, STRIDE, format, handle, ());
                pool.destroy();

                Ok((buffer, Box::new(file)))
            }
            Memory::Dma(manager) => {
                let (mut backing, memory) = OutputMemory::wayland_pool(BYTES)?;
                backing.copy(0, &pixels)?;

                let fd = Udmabuf::open()?.create(memory.as_fd(), 0, BYTES as u64)?;
                let params = manager.create_params(handle, ());
                params.add(fd.as_fd(), 0, 0, STRIDE as u32, 0, 0);

                let flags = params::Flags::empty();
                let buffer = params.create_immed(width, height, XR24, flags, handle, ());
                params.destroy();

                Ok((buffer, Box::new((backing, memory, fd))))
            }
            Memory::Gpu(manager, device, modifier) => {
                let packed: Vec<u8> = pixels
                    .as_chunks::<{ STRIDE as usize }>()
                    .0
                    .iter()
                    .take(height as usize)
                    .flat_map(|row| &row[..width as usize * 4])
                    .copied()
                    .collect();
                let size = (width as u32, height as u32);
                let content = Content::Pixels(&packed);
                let (fd, layouts) = export_image(device, *modifier, size.0, size.1, content)?;

                let params = manager.create_params(handle, ());

                for (index, (offset, stride)) in layouts.into_iter().enumerate() {
                    params.add(fd.as_fd(), index as u32, offset.try_into()?, stride, 0, 0);
                }

                let format = u32::from_le_bytes(*b"AR24");
                let flags = params::Flags::empty();
                let buffer = params.create_immed(width, height, format, flags, handle, ());
                params.destroy();

                Ok((buffer, Box::new(fd)))
            }
        }
    }
}
