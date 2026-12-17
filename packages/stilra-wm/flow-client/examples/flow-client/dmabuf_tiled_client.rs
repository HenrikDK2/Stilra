//! A game-like client: fullscreen tiled (non-LINEAR) GPU dma-bufs, then windowed.
//!
//! Steps, each started by one stdin byte and ended by a stderr line:
//! `tiled frame` (red, fullscreen), `tiled replaced` (green; with `-fence` its acquire
//! fence is the sync file on stdout, still pending when the frame callback arrives),
//! `tiled windowed` (fullscreen left, no new buffer), `tiled next` (blue). Prints
//! `tiled unsupported` and exits when the device has no single-plane tiled modifier.
use super::*;
use std::io::Read;
use stilra_sys_dmabuf::dmabuf::{Access, import_sync_file};

const SIZE: (u32, u32) = (320, 240);

/// The device the client renders with, its tiled modifier, and the dma-buf global.
#[derive(Clone, Copy)]
struct Producer<'a> {
    dev: &'a Rc<Device>,
    manager: &'a manager::ZwpLinuxDmabufV1,
    modifier: Modifier,
}

pub(super) fn exercise(
    mode: &str,
    client: &mut Client,
    manager: &manager::ZwpLinuxDmabufV1,
    queue: &mut wayland_client::EventQueue<Client>,
    role: Option<&xdg_toplevel::XdgToplevel>,
    dev: &Rc<Device>,
) -> Result<()> {
    let role = role.ok_or("tiled modes need a toplevel")?;

    // wm accepts the modifiers its copier imports, on this same device. Metadata planes
    // (DCC) stay out: scanout of them needs real hardware.
    let exportable = dev.modifiers(Format::AR24)?;
    let tiled = dev
        .copy_modifiers(Format::XR24)?
        .into_iter()
        .find(|modifier| {
            modifier.value != 0
                && modifier.planes == 1
                && exportable.iter().any(|other| other.value == modifier.value)
        });
    let linear = exportable
        .iter()
        .copied()
        .find(|modifier| modifier.value == 0);

    let (Some(modifier), Some(linear)) = (tiled, linear) else {
        eprintln!("tiled unsupported");
        return Ok(());
    };

    // wm advertises modifiers once its copier opened, on the first composed GPU buffer.
    let handle = &queue.handle();
    let black = Content::Solid([0., 0., 0., 1.]);
    let warm_up = super::buffer(dev, linear, manager, handle, (160, 120), black)?;
    client.surface.attach(Some(&warm_up), 0, 0);
    client.surface.damage(0, 0, 160, 120);
    present(client, queue)?;

    let producer = Producer {
        dev,
        manager,
        modifier,
    };

    role.set_fullscreen(None);
    queue.roundtrip(client)?;

    let red = show(client, queue, &producer, [1., 0., 0., 1.], false)?;
    eprintln!("tiled frame");
    std::io::stdin().read_exact(&mut [0])?;

    let fenced = mode.ends_with("-fence");
    let green = show(client, queue, &producer, [0., 1., 0., 1.], fenced)?;
    eprintln!("tiled replaced");
    std::io::stdin().read_exact(&mut [0])?;

    role.unset_fullscreen();
    queue.roundtrip(client)?;
    present(client, queue)?;
    eprintln!("tiled windowed");
    std::io::stdin().read_exact(&mut [0])?;

    let blue = show(client, queue, &producer, [0., 0., 1., 1.], false)?;
    eprintln!("tiled next");
    std::io::stdin().read_exact(&mut [0])?;

    for buffer in [warm_up, red, green, blue] {
        buffer.destroy();
    }

    Ok(())
}

/// Commits an opaque output-sized XR24 buffer of `color` and waits for its frame
/// callback. With `fenced`, the stdout sync file gates the buffer's contents.
fn show(
    client: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    producer: &Producer<'_>,
    color: [f32; 4],
    fenced: bool,
) -> Result<wl_buffer::WlBuffer> {
    let Producer {
        dev,
        manager,
        modifier,
    } = *producer;
    let handle = &queue.handle();
    let content = Content::Solid(color);
    let (buffer, fd) = super::export(dev, (b"XR24", modifier), manager, handle, SIZE, content)?;

    if fenced {
        import_sync_file(fd.as_fd(), Access::Write, std::io::stdout().as_fd())?;
    }

    client.surface.attach(Some(&buffer), 0, 0);
    client.surface.damage(0, 0, SIZE.0 as i32, SIZE.1 as i32);
    present(client, queue)?;

    // Configure events redraw the client's buffer: keep it this one, not the shm fill.
    client.buffer = buffer.clone();

    Ok(buffer)
}

/// Commits with a frame callback and waits for it.
fn present(client: &mut Client, queue: &mut wayland_client::EventQueue<Client>) -> Result<()> {
    client.surface.frame(&queue.handle(), ());
    client.done = false;
    client.surface.commit();

    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    Ok(())
}
