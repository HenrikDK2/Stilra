//! Client buffers rendered by the GPU: device images exported as linux-dmabuf buffers.
//!
//! Static rows fill each image once. The game row submits a clear to a persistent
//! slot each frame and forwards its GPU completion fence.
use crate::{Result, surface::Surface, udmabuf::Layout};
use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    sync::OnceLock,
};

use stilra_sys_vulkan::vk::{
    Device, Format, Modifier,
    external::producer::{ClearImage, Content, export_image},
};

use wayland_client::{Connection, Dispatch, QueueHandle, globals::GlobalList, protocol::wl_buffer};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::Flags,
    zwp_linux_dmabuf_v1::{Event, ZwpLinuxDmabufV1},
};

/// Environment variable selecting static (`gpu`) or rendered (`gpu-game`) slots.
const BUFFER_KIND_VARIABLE: &str = "WM_BENCH_BUFFER";

/// Render node the images are allocated on, like a game on the default GPU.
const RENDER_NODE: &str = "/dev/dri/renderD128";

/// `XR24` and `AR24` fourcc codes; both share the AR24 memory layout the producer writes.
const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
const ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

/// AR24 modifiers the compositor advertised at bind; set once by `advertise`.
static ADVERTISED: OnceLock<Vec<u64>> = OnceLock::new();

/// True when the environment asks for GPU-rendered buffers.
pub(crate) fn requested() -> bool {
    matches!(
        std::env::var(BUFFER_KIND_VARIABLE).as_deref(),
        Ok("gpu" | "gpu-game")
    )
}

/// Collects the compositor's advertised AR24 modifiers (linux-dmabuf version 3
/// `modifier` events), as a game's WSI does before it allocates its swapchain.
pub(crate) fn advertise(connection: &Connection, globals: &GlobalList) -> Result<()> {
    let mut queue = connection.new_event_queue();
    let manager = globals.bind::<ZwpLinuxDmabufV1, Advertised, _>(&queue.handle(), 3..=3, ())?;
    let mut advertised = Advertised::default();
    queue.roundtrip(&mut advertised)?;
    manager.destroy();
    ADVERTISED
        .set(advertised.modifiers)
        .map_err(|_| "modifiers already advertised")?;

    Ok(())
}

/// Receiver of the `modifier` events `advertise` waits for.
#[derive(Default)]
struct Advertised {
    modifiers: Vec<u64>,
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Advertised {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufV1,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Event::Modifier {
            format,
            modifier_hi,
            modifier_lo,
        } = event
            && format == ARGB8888
        {
            state
                .modifiers
                .push(u64::from(modifier_hi) << 32 | u64::from(modifier_lo));
        }
    }
}

/// Allocates device images in the first tiled modifier the compositor advertised,
/// LINEAR otherwise: the software renderer advertises tiled modifiers only once its
/// copier opened, so a game started first gets LINEAR there too.
pub(crate) struct Exporter {
    device: Rc<Device>,
    modifier: Modifier,
}

/// Device storage that can be presented as a fresh Wayland buffer after release.
pub(crate) struct Image {
    storage: Storage,
    modifier: u64,
    layout: Layout,
}

enum Storage {
    Static(OwnedFd, Vec<(u64, u32)>),
    Dynamic(Box<ClearImage>),
}

pub(crate) fn renders() -> bool {
    std::env::var(BUFFER_KIND_VARIABLE).as_deref() == Ok("gpu-game")
}

impl Exporter {
    pub(crate) fn new() -> Result<Self> {
        use std::os::unix::fs::MetadataExt;

        let node = std::fs::metadata(RENDER_NODE)?.rdev();
        let device = Rc::new(Device::open(node)?);
        let accepted = ADVERTISED.get().ok_or("modifiers not advertised yet")?;
        let modifiers = device.modifiers(Format::AR24)?;
        let tiled = modifiers
            .iter()
            .find(|modifier| modifier.value != 0 && accepted.contains(&modifier.value));
        let linear = modifiers.iter().find(|modifier| modifier.value == 0);
        let modifier = *tiled
            .or(linear)
            .ok_or("render node exports no AR24 modifier")?;
        eprintln!("gpu buffers modifier {:#x}", modifier.value);

        Ok(Self { device, modifier })
    }

    /// One compositor-visible buffer holding `pixels`, tightly packed AR24 rows.
    pub(crate) fn image(&self, pixels: &[u8], layout: Layout) -> Result<Image> {
        let (width, height) = (layout.width as u32, layout.height as u32);
        let content = Content::Pixels(pixels);
        let (fd, planes) = export_image(&self.device, self.modifier, width, height, content)?;

        Ok(Image {
            storage: Storage::Static(fd, planes),
            modifier: self.modifier.value,
            layout,
        })
    }

    pub(crate) fn render_image(&self, index: i32, layout: Layout) -> Result<Image> {
        let color = if index == 0 {
            [0.2, 0.4, 0.8, 1.0]
        } else {
            [0.8, 0.4, 0.2, 1.0]
        };
        let image = ClearImage::new(
            &self.device,
            self.modifier,
            layout.width as u32,
            layout.height as u32,
            color,
        )?;

        Ok(Image {
            storage: Storage::Dynamic(Box::new(image)),
            modifier: self.modifier.value,
            layout,
        })
    }
}

impl Image {
    pub(crate) fn draw(&mut self) -> Result<Option<OwnedFd>> {
        match &mut self.storage {
            Storage::Static(..) => Ok(None),
            Storage::Dynamic(image) => Ok(Some(image.draw()?)),
        }
    }

    pub(crate) fn buffer(
        &self,
        manager: &ZwpLinuxDmabufV1,
        queue_handle: &QueueHandle<Surface>,
    ) -> Result<wl_buffer::WlBuffer> {
        let request = manager.create_params(queue_handle, ());
        let (high, low) = ((self.modifier >> 32) as u32, self.modifier as u32);
        let layout = self.layout;

        let (fd, planes): (BorrowedFd<'_>, &[_]) = match &self.storage {
            Storage::Static(fd, planes) => (fd.as_fd(), planes),
            Storage::Dynamic(image) => (image.fd(), image.planes()),
        };

        for (index, &(offset, stride)) in planes.iter().enumerate() {
            request.add(fd, index as u32, offset.try_into()?, stride, high, low);
        }

        let format = if layout.alpha { ARGB8888 } else { XRGB8888 };
        let buffer = request.create_immed(
            layout.width,
            layout.height,
            format,
            Flags::empty(),
            queue_handle,
            (),
        );
        request.destroy();

        Ok(buffer)
    }
}
