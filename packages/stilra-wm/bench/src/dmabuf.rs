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

const WIDTH: i32 = 1024;
const HEIGHT: i32 = 768;
const BAND: i32 = 96;
const LATE_MS: u64 = 80;

struct Client {
    done: bool,
}

noop_core!(
    Client: wl_compositor::WlCompositor, wl_surface::WlSurface, wl_buffer::WlBuffer,
    dmabuf::ZwpLinuxDmabufV1, WpColorManagerV1, creator::WpImageDescriptionCreatorParamsV1,
    described::WpImageDescriptionV1, color_surface::WpColorManagementSurfaceV1,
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
    wayland_client::event_created_child!(Client, params::ZwpLinuxBufferParamsV1, [0 => (wl_buffer::WlBuffer, ())]);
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
            (),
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
        let top = (n as i32 * 16) % (HEIGHT - BAND);
        self.pixels
            .fill_pixels((top * WIDTH) as usize, (BAND * WIDTH) as usize, color(n));
    }
}

/// PQ and BT.2020 image description, for the surface of an HDR client.
fn tag_hdr(
    globals: &wayland_client::globals::GlobalList,
    queue: &QueueHandle<Client>,
    surface: &wl_surface::WlSurface,
) -> Result<()> {
    let colors: WpColorManagerV1 = globals.bind(queue, 1..=1, ())?;
    let request = colors.create_parametric_creator(queue, ());
    request.set_tf_named(manager::TransferFunction::St2084Pq);
    request.set_primaries_named(manager::Primaries::Bt2020);
    let description = request.create(queue, ());
    colors
        .get_surface(surface, queue, ())
        .set_image_description(&description, manager::RenderIntent::Perceptual);

    Ok(())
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
    let mut client = Client { done: false };
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let wm_base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=6, ())?;
    let manager: dmabuf::ZwpLinuxDmabufV1 = globals.bind(q, 4..=4, ())?;
    let surface = compositor.create_surface(q, ());
    let xdg: xdg_surface::XdgSurface = wm_base.get_xdg_surface(&surface, q, ());
    xdg.get_toplevel(q, ()).set_app_id("wm-bench".into());

    let fourcc = if hdr { b"XR30" } else { b"XR24" };
    let mut slots = [
        Slot::new(&manager, q, fourcc)?,
        Slot::new(&manager, q, fourcc)?,
    ];
    let color = |n: u64| {
        let level = (n as u32 * 37) & 0x3ff;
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

    if hdr {
        tag_hdr(&globals, q, &surface)?;
    }

    let late = device
        .as_ref()
        .map(|device| -> Result<_> {
            let manager: syncobj::WpLinuxDrmSyncobjManagerV1 = globals.bind(q, 1..=1, ())?;
            let (acquire, release) = (device.create()?, device.create()?);
            let acquire_object = manager.import_timeline(acquire.export()?.as_fd(), q, ());
            let release_object = manager.import_timeline(release.export()?.as_fd(), q, ());

            Ok((
                manager.get_surface(&surface, q, ()),
                acquire,
                acquire_object,
                release,
                release_object,
            ))
        })
        .transpose()?;

    surface.commit();
    queue.roundtrip(&mut client)?;

    for n in 0u64.. {
        let slot = &mut slots[(n % 2) as usize];
        slot.paint(n, color);
        surface.attach(Some(&slot.buffer), 0, 0);
        surface.damage(0, 0, WIDTH, HEIGHT);
        surface.frame(q, ());
        client.done = false;

        if let Some((sync, _, acquire, _, release)) = &late {
            sync.set_acquire_point(acquire, 0, n as u32 + 1);
            sync.set_release_point(release, 0, n as u32 + 1);
        }

        surface.commit();
        queue.flush()?;

        if let Some((_, acquire, ..)) = &late {
            Timer::sleep(Duration::from_millis(LATE_MS))?;
            acquire.signal(n + 1)?;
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
