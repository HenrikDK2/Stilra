//! Explicit sync (`wp_linux_drm_syncobj_v1`) client for the syncobj flows.
//!
//! `dma-syncobj-{pixels,gpu,fullscreen,fence}` commit a dma-buf behind an acquire
//! point, then replace it and wait for the first buffer's release point.
//! `dma-syncobj-err-<case>` triggers one protocol error.
use super::*;
use std::rc::Rc;

use stilra_sys::drm::syncobj::{SyncDevice, Timeline};
use stilra_sys::event::Poll;
use stilra_sys::vk::{Device, Format, external::producer::Content};
use wayland_protocols::wp::linux_drm_syncobj::v1::client::{
    wp_linux_drm_syncobj_manager_v1 as syncobj, wp_linux_drm_syncobj_surface_v1 as sync_surface,
    wp_linux_drm_syncobj_timeline_v1 as timeline,
};

delegate_noop!(Client: ignore syncobj::WpLinuxDrmSyncobjManagerV1);
delegate_noop!(Client: ignore sync_surface::WpLinuxDrmSyncobjSurfaceV1);
delegate_noop!(Client: ignore timeline::WpLinuxDrmSyncobjTimelineV1);

/// A 320x240 XR24 udmabuf and the memory it keeps alive.
struct Udma {
    buffer: wl_buffer::WlBuffer,
    _fd: std::os::fd::OwnedFd,
    _memory: File,
}

/// A udmabuf with `pixel(i)` at pixel index `i`.
fn udmabuf(
    manager: &manager::ZwpLinuxDmabufV1,
    handle: &QueueHandle<Client>,
    pixel: impl Fn(usize) -> [u8; 4],
) -> Result<Udma> {
    let size = 320 * 240 * 4;
    let (mut backing, memory) = OutputMemory::wayland_pool(size)?;
    let pixels = (0..size / 4).flat_map(pixel).collect::<Vec<_>>();
    backing.copy(0, &pixels)?;

    let fd = Udmabuf::open()?.create(memory.as_fd(), 0, size as u64)?;
    let params = manager.create_params(handle, ());
    params.add(fd.as_fd(), 0, 0, 1280, 0, 0);
    let buffer = params.create_immed(320, 240, XR24, params::Flags::empty(), handle, ());
    params.destroy();

    Ok(Udma {
        buffer,
        _fd: fd,
        _memory: memory,
    })
}

/// The first and the replacement buffer of `mode`.
fn buffers(
    mode: &str,
    manager: &manager::ZwpLinuxDmabufV1,
    handle: &QueueHandle<Client>,
) -> Result<(wl_buffer::WlBuffer, wl_buffer::WlBuffer, Vec<Udma>)> {
    if mode == "dma-syncobj-gpu" {
        // Device images without a CPU mapping: Vulkan samples them in place.
        let node = std::fs::metadata("/dev/dri/renderD128")?.rdev();
        let device = Rc::new(Device::open(node)?);
        let modifier = device
            .modifiers(Format::AR24)?
            .into_iter()
            .find(|modifier| modifier.value == 0)
            .ok_or("missing LINEAR")?;
        let solid = |color| {
            gpu::export(
                &device,
                (b"AR24", modifier),
                manager,
                handle,
                (320, 240),
                Content::Solid(color),
            )
            .map(|(buffer, _)| buffer)
        };

        return Ok((
            solid([1., 0., 0., 1.])?,
            solid([0., 1., 0., 1.])?,
            Vec::new(),
        ));
    }

    let first = udmabuf(manager, handle, |i| [i as u8, (i / 320) as u8, 95, 255])?;
    let second = udmabuf(manager, handle, |i| {
        if i == 320 * 10 + 10 {
            [21, 22, 23, 255]
        } else {
            [0, 0, 0, 255]
        }
    })?;

    Ok((
        first.buffer.clone(),
        second.buffer.clone(),
        vec![first, second],
    ))
}

/// Blocks until `point` of `timeline` signals.
fn wait_signaled(timeline: &Timeline, point: u64) -> Result<()> {
    let eventfd = timeline.eventfd(point, false)?;
    let poll = Poll::new()?;
    poll.watch(eventfd.as_fd(), 0)?;
    poll.wait()?;

    Ok(())
}

fn commit_frame(
    client: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    buffer: &wl_buffer::WlBuffer,
) -> Result<()> {
    client.surface.attach(Some(buffer), 0, 0);
    client.surface.damage(0, 0, 320, 240);
    client.surface.frame(&queue.handle(), ());
    client.done = false;
    client.surface.commit();
    queue.roundtrip(client)?;

    Ok(())
}

fn wait_frame(client: &mut Client, queue: &mut wayland_client::EventQueue<Client>) -> Result<()> {
    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    Ok(())
}

/// The client's globals and connection.
pub(super) struct Context<'a> {
    pub(super) globals: &'a GlobalList,
    pub(super) manager: &'a manager::ZwpLinuxDmabufV1,
    pub(super) conn: &'a Connection,
}

pub(super) fn exercise(
    mode: &str,
    client: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    context: &Context<'_>,
) -> Result<()> {
    let handle = &queue.handle();
    let manager = context.manager;

    let Some(device) = SyncDevice::open() else {
        eprintln!("syncobj skip");
        return Ok(());
    };

    let syncobj: syncobj::WpLinuxDrmSyncobjManagerV1 = context.globals.bind(handle, 1..=1, ())?;

    if let Some(case) = mode.strip_prefix("dma-syncobj-err-") {
        return error(case, client, queue, context, &syncobj, &device);
    }

    let import = |timeline: &Timeline| -> Result<timeline::WpLinuxDrmSyncobjTimelineV1> {
        Ok(syncobj.import_timeline(timeline.export()?.as_fd(), handle, ()))
    };

    let acquire = device.create()?;
    let release = device.create()?;
    let (acquire_object, release_object) = (import(&acquire)?, import(&release)?);
    let sync = syncobj.get_surface(&client.surface, handle, ());

    let (first, second, _memory) = buffers(mode, manager, handle)?;
    let fence = mode == "dma-syncobj-fence";

    if fence {
        // The point gets the flow's unsignaled sync_file: submitted, not signaled.
        acquire.signal_with(1, std::io::stdout().as_fd())?;
    }

    sync.set_acquire_point(&acquire_object, 0, 1);
    sync.set_release_point(&release_object, 0, 1);
    commit_frame(client, queue, &first)?;
    eprintln!("syncobj commit");
    let mut go = [0];

    if !fence {
        std::io::stdin().read_exact(&mut go)?;
        acquire.signal(1)?;
    }

    wait_frame(client, queue)?;
    eprintln!("syncobj frame");
    assert!(!release.signaled(1)?, "release point signaled while shown");
    std::io::stdin().read_exact(&mut go)?;

    // The replacement's acquire point signaled before its commit.
    let next_release = device.create()?;
    let next_release_object = import(&next_release)?;
    acquire.signal(2)?;
    sync.set_acquire_point(&acquire_object, 0, 2);
    sync.set_release_point(&next_release_object, 0, 1);
    commit_frame(client, queue, &second)?;
    wait_frame(client, queue)?;
    eprintln!("syncobj replaced");
    wait_signaled(&release, 1)?;
    eprintln!("syncobj released");
    std::io::stdin().read_exact(&mut go)?;

    Ok(())
}

/// Triggers the protocol error `case` and checks the object and code it names.
fn error(
    case: &str,
    client: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    context: &Context<'_>,
    syncobj: &syncobj::WpLinuxDrmSyncobjManagerV1,
    device: &SyncDevice,
) -> Result<()> {
    let handle = &queue.handle();
    let manager = context.manager;
    let first = device.create()?;
    let second = device.create()?;
    let timeline = syncobj.import_timeline(first.export()?.as_fd(), handle, ());
    let other = syncobj.import_timeline(second.export()?.as_fd(), handle, ());
    let dma = udmabuf(manager, handle, |_| [0, 0, 0, 255])?;

    let (object, code) = match case {
        "exists" => {
            syncobj.get_surface(&client.surface, handle, ());
            syncobj.get_surface(&client.surface, handle, ());
            (syncobj.id(), 0)
        }
        "timeline" => {
            let (_, not_syncobj) = OutputMemory::wayland_pool(4096)?;
            syncobj.import_timeline(not_syncobj.as_fd(), handle, ());
            (syncobj.id(), 1)
        }
        "surface" => {
            let compositor: wl_compositor::WlCompositor =
                context.globals.bind(handle, 1..=4, ())?;
            let surface = compositor.create_surface(handle, ());
            let sync = syncobj.get_surface(&surface, handle, ());
            surface.destroy();
            sync.set_acquire_point(&timeline, 0, 1);
            (sync.id(), 1)
        }
        _ => {
            let sync = syncobj.get_surface(&client.surface, handle, ());

            let (acquire, release, buffer, code) = match case {
                "shm" => (Some(1), Some(2), Some(&client.buffer), 2),
                "buffer" => (Some(1), Some(2), None, 3),
                "acquire" => (None, Some(2), Some(&dma.buffer), 4),
                "release" => (Some(1), None, Some(&dma.buffer), 5),
                "conflict" => (Some(2), Some(2), Some(&dma.buffer), 6),
                _ => return Err("unknown syncobj error case".into()),
            };

            if let Some(point) = acquire {
                sync.set_acquire_point(&timeline, 0, point);
            }

            if let Some(point) = release {
                let release_timeline = if case == "conflict" {
                    &timeline
                } else {
                    &other
                };
                sync.set_release_point(release_timeline, 0, point);
            }

            if let Some(buffer) = buffer {
                client.surface.attach(Some(buffer), 0, 0);
            }

            client.surface.commit();
            (sync.id(), code)
        }
    };

    assert!(queue.roundtrip(client).is_err());
    let error = context.conn.protocol_error().unwrap();
    assert_eq!(
        (error.object_id, error.code),
        (object.protocol_id(), code),
        "{case}: {error:?}"
    );
    eprintln!("syncobj error {case}");

    Ok(())
}
