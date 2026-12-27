//! `wm-bench dmabuf hdr|late`: dma-buf clients for the paths the shm fillers never reach.
//! `hdr` commits XR30 buffers tagged PQ and BT.2020; `late` commits XR24 buffers behind a
//! `wp_linux_drm_syncobj` acquire point that signals 80 ms after each commit. Both need
//! `/dev/udmabuf`; `late` also a DRM sync device. Prints `mapped` after the first frame.
use super::Result;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::{fs::File, time::Duration};
use stilra_sys::{event::Timer, memory::OutputMemory};
use stilra_sys_display::drm::syncobj::SyncDevice;
use stilra_sys_dmabuf::dmabuf::Udmabuf;
use stilra_wlclient::{ignore_registry, noop_core, xdg_ack, xdg_ping};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_buffer, wl_callback, wl_compositor, wl_surface},
};
use wayland_protocols::wp::{
    color_management::v1::client::{
        wp_color_management_surface_v1 as color_surface,
        wp_color_manager_v1::{self as manager, WpColorManagerV1},
        wp_image_description_creator_params_v1 as creator, wp_image_description_v1 as described,
    },
    linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dmabuf,
    },
    linux_drm_syncobj::v1::client::{
        wp_linux_drm_syncobj_manager_v1 as syncobj,
        wp_linux_drm_syncobj_surface_v1 as sync_surface,
        wp_linux_drm_syncobj_timeline_v1 as timeline,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

mod hdr;
mod release;

const WIDTH: i32 = 1024;
const HEIGHT: i32 = 768;
const BAND: i32 = 96;
const LATE_MS: u64 = 80;

#[derive(Default)]
struct Client {
    busy: [bool; 2],
    description: Option<Result<()>>,
    done: bool,
}

noop_core!(
    Client: wl_compositor::WlCompositor, wl_surface::WlSurface,
    dmabuf::ZwpLinuxDmabufV1, WpColorManagerV1, creator::WpImageDescriptionCreatorParamsV1,
    color_surface::WpColorManagementSurfaceV1,
    syncobj::WpLinuxDrmSyncobjManagerV1, sync_surface::WpLinuxDrmSyncobjSurfaceV1,
    timeline::WpLinuxDrmSyncobjTimelineV1, xdg_toplevel::XdgToplevel
);
ignore_registry!(Client);
xdg_ping!(Client);
xdg_ack!(Client);

impl Dispatch<params::ZwpLinuxBufferParamsV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &params::ZwpLinuxBufferParamsV1,
        _: params::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    wayland_client::event_created_child!(Client, params::ZwpLinuxBufferParamsV1, [0 => (wl_buffer::WlBuffer, None::<usize>)]);
}

impl Dispatch<wl_callback::WlCallback, ()> for Client {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.done = true;
    }
}

/// One dma-buf and the memory behind it.
struct Slot {
    buffer: wl_buffer::WlBuffer,
    pixels: OutputMemory,
    _memory: File,
    _fd: OwnedFd,
}

impl Slot {
    fn new(
        manager: &dmabuf::ZwpLinuxDmabufV1,
        queue: &QueueHandle<Client>,
        fourcc: &[u8; 4],
        index: usize,
    ) -> Result<Self> {
        let size = (WIDTH * HEIGHT * 4) as usize;
        let (pixels, memory) = OutputMemory::wayland_pool(size)?;
        let fd = Udmabuf::open()?.create(memory.as_fd(), 0, size as u64)?;
        let request = manager.create_params(queue, ());
        request.add(fd.as_fd(), 0, 0, WIDTH as u32 * 4, 0, 0);
        let buffer = request.create_immed(
            WIDTH,
            HEIGHT,
            u32::from_le_bytes(*fourcc),
            params::Flags::empty(),
            queue,
            Some(index),
        );
        request.destroy();

        Ok(Self {
            buffer,
            pixels,
            _memory: memory,
            _fd: fd,
        })
    }

    /// Paint the band for frame `n`; the rest keeps the first frame's fill.
    fn paint(&mut self, n: u64, color: impl Fn(u64) -> u32) {
        let top = (n % (HEIGHT - BAND) as u64) as i32 * 16 % (HEIGHT - BAND);
        self.pixels
            .fill_pixels((top * WIDTH) as usize, (BAND * WIDTH) as usize, color(n));
    }
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let hdr = match args.first().map(String::as_str) {
        Some("hdr") => true,
        Some("late") => false,
        _ => return Err("dmabuf takes hdr or late".into()),
    };
    let device = (!hdr)
        .then(|| SyncDevice::open().ok_or("no DRM sync device for late fences"))
        .transpose()?;
    let conn = super::private_connection()?;
    let (globals, mut queue) = registry_queue_init::<Client>(&conn)?;
    let q = &queue.handle();
    let mut client = Client::default();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let wm_base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=6, ())?;
    let manager: dmabuf::ZwpLinuxDmabufV1 = globals.bind(q, 4..=4, ())?;
    let surface = compositor.create_surface(q, ());
    let xdg: xdg_surface::XdgSurface = wm_base.get_xdg_surface(&surface, q, ());
    xdg.get_toplevel(q, ()).set_app_id("wm-bench".into());

    let fourcc = if hdr { b"XR30" } else { b"XR24" };
    let mut slots = [
        Slot::new(&manager, q, fourcc, 0)?,
        Slot::new(&manager, q, fourcc, 1)?,
    ];
    let color = |n: u64| {
        let level = (n as u32).wrapping_mul(37) & 0x3ff;
        if hdr {
            // x2r10g10b10, up to PQ 75%.
            (level << 20) | (0x300 << 10) | 0x100
        } else {
            0xff00_0000 | ((level >> 2) << 16) | 0x4000
        }
    };

    for slot in &mut slots {
        slot.pixels
            .fill_pixels(0, (WIDTH * HEIGHT) as usize, color(0));
    }

    let mut late = device
        .as_ref()
        .map(|device| release::Late::new(device, &globals, q, &surface))
        .transpose()?;
    surface.commit();
    queue.roundtrip(&mut client)?;

    if hdr {
        hdr::tag(&globals, &mut queue, &mut client, &surface)?;
    }

    for n in 0..u64::MAX {
        let preferred = (n % 2) as usize;
        let index = match &mut late {
            Some(sync) => sync.reserve(preferred, n + 1)?,
            None => client.reserve(preferred, &mut queue)?,
        };
        let slot = &mut slots[index];
        slot.paint(n, color);
        surface.attach(Some(&slot.buffer), 0, 0);
        surface.damage(0, 0, WIDTH, HEIGHT);
        surface.frame(q, ());
        client.done = false;

        surface.commit();
        queue.flush()?;

        if let Some(sync) = &late {
            sync.signal()?;
        }

        while !client.done {
            queue.blocking_dispatch(&mut client)?;
        }

        if n == 0 {
            println!("mapped");
            io::stdout().flush()?;
        }
    }

    Ok(())
}
