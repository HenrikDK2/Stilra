use super::*;
use std::{os::fd::OwnedFd, rc::Rc};
use stilra_sys_vulkan::vk::{
    Device, Format, Modifier,
    external::producer::{Content, export_image, export_image_as},
};

#[path = "dmabuf_tiled_client.rs"]
mod tiled;

fn buffer(
    dev: &Rc<Device>,
    modifier: Modifier,
    manager: &manager::ZwpLinuxDmabufV1,
    handle: &QueueHandle<Client>,
    size: (u32, u32),
    content: Content,
) -> Result<wl_buffer::WlBuffer> {
    let (buffer, _) = export(dev, (b"AR24", modifier), manager, handle, size, content)?;

    Ok(buffer)
}

/// A device image shared as a `wl_buffer` of `fourcc`, and its dma-buf.
pub(super) fn export(
    dev: &Rc<Device>,
    (fourcc, modifier): (&[u8; 4], Modifier),
    manager: &manager::ZwpLinuxDmabufV1,
    handle: &QueueHandle<Client>,
    size: (u32, u32),
    content: Content,
) -> Result<(wl_buffer::WlBuffer, OwnedFd)> {
    let (width, height) = size;
    let format = Format::from_fourcc(*fourcc).ok_or("unsupported export fourcc")?;
    let (fd, layouts) = export_image_as(dev, (format, modifier), width, height, content)?;
    let params = manager.create_params(handle, ());
    let (high, low) = ((modifier.value >> 32) as u32, modifier.value as u32);

    for (index, (offset, stride)) in layouts.into_iter().enumerate() {
        params.add(
            fd.as_fd(),
            index as u32,
            offset.try_into()?,
            stride,
            high,
            low,
        );
    }

    let buffer = params.create_immed(
        width as i32,
        height as i32,
        u32::from_le_bytes(*fourcc),
        params::Flags::empty(),
        handle,
        (),
    );
    params.destroy();

    Ok((buffer, fd))
}

pub(super) fn exercise(
    mode: &str,
    client: &mut Client,
    manager: &manager::ZwpLinuxDmabufV1,
    queue: &mut wayland_client::EventQueue<Client>,
    role: Option<&xdg_toplevel::XdgToplevel>,
) -> Result<()> {
    let handle = &queue.handle();

    let node = if std::env::var_os("WM_COPY_FLOW_NODE").is_some() {
        0
    } else {
        std::fs::metadata("/dev/dri/renderD128")?.rdev()
    };
    let dev = Rc::new(Device::open(node)?);

    if mode.starts_with("dma-gpu-tiled") {
        return tiled::exercise(mode, client, manager, queue, role, &dev);
    }

    let modifier = dev
        .modifiers(Format::AR24)?
        .into_iter()
        .find(|m| m.value == 0)
        .ok_or("missing LINEAR")?;
    if mode == "dma-gpu-profile" {
        return profile(client, manager, queue, &dev, modifier);
    }

    if mode == "dma-gpu-sampled" {
        return tiled(client, manager, queue, &dev, modifier);
    }

    let sizes = if mode == "dma-gpu-bench" {
        vec![(5120, 1440)]
    } else {
        vec![(320, 240), (320, 240), (160, 120)]
    };

    for (frame, (width, height)) in sizes.into_iter().enumerate() {
        let color = if frame == 0 {
            [1., 0., 0., 1.]
        } else {
            [0., 1., 0., 1.]
        };
        let buffer = buffer(
            &dev,
            modifier,
            manager,
            handle,
            (width, height),
            Content::Solid(color),
        )?;
        client.surface.attach(Some(&buffer), 0, 0);

        if frame == 1 {
            client.surface.damage(10, 10, 1, 1);
        } else {
            client.surface.damage(0, 0, width as i32, height as i32);
        }

        client.surface.frame(handle, ());
        client.done = false;
        queue.roundtrip(client)?;
        eprintln!("gpu ready");
        std::io::stdin().read_exact(&mut [0])?;
        let start = std::time::Instant::now();
        client.surface.commit();

        if mode == "dma-gpu-disconnect" {
            // Destroy the role in the same dispatch batch as the commit,
            // before the compositor can process its epoll completion.
            role.ok_or("missing toplevel")?.destroy();
            queue.roundtrip(client)?;
            return Ok(());
        }

        while !client.done {
            queue.blocking_dispatch(client)?;
        }

        eprintln!("gpu frame {:.3}", start.elapsed().as_secs_f64() * 1000.);
        std::io::stdin().read_exact(&mut [0])?;
        buffer.destroy();
    }

    Ok(())
}

/// AR24 rows whose bytes vary with x and y, so a wrong tiling layout shows.
fn pattern(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);

    for y in 0..height {
        for x in 0..width {
            pixels.extend([x as u8, y as u8, (x / 3 + y * 2) as u8, 0xff]);
        }
    }

    pixels
}

/// Commits patterns in the first non-LINEAR modifier both the device exports
/// and the compositor accepts: a full frame, a second buffer changed only
/// inside its damage, then the first buffer again, after a `linear` warm-up
/// commit. Prints "gpu skip" when the device has no such modifier.
fn tiled(
    client: &mut Client,
    manager: &manager::ZwpLinuxDmabufV1,
    queue: &mut wayland_client::EventQueue<Client>,
    device: &Rc<Device>,
    linear: Modifier,
) -> Result<()> {
    let handle = &queue.handle();
    let dimension =
        |name: &str, default: u32| std::env::var(name).map_or(Ok(default), |value| value.parse());
    let (width, height) = (
        dimension("WM_COPY_WIDTH", 320)?,
        dimension("WM_COPY_HEIGHT", 240)?,
    );
    let first = pattern(width, height);
    let mut second = first.clone();

    // Invert the color of the top-left quarter, which the second commit damages.
    for row in second
        .chunks_exact_mut(width as usize * 4)
        .take(height as usize / 2)
    {
        for pixel in row[..width as usize / 2 * 4].as_chunks_mut::<4>().0 {
            for channel in &mut pixel[..3] {
                *channel = !*channel;
            }
        }
    }

    let accepted: Vec<u64> = device
        .copy_modifiers(Format::AR24)?
        .iter()
        .map(|modifier| modifier.value)
        .collect();
    let exports = |modifier: &Modifier| {
        modifier.value != 0
            && accepted.contains(&modifier.value)
            && export_image(device, *modifier, width, height, Content::Solid([0.; 4])).is_ok()
    };

    let Some(tiled) = device.modifiers(Format::AR24)?.into_iter().find(exports) else {
        eprintln!("gpu skip");
        return Ok(());
    };

    // The compositor accepts the copier's modifiers once its device is open;
    // a LINEAR commit opens it when no renderer did at startup.
    let size = (width, height);
    let warmup = buffer(
        device,
        linear,
        manager,
        handle,
        size,
        Content::Pixels(&first),
    )?;
    client.surface.attach(Some(&warmup), 0, 0);
    client.surface.damage(0, 0, width as i32, height as i32);
    client.surface.frame(handle, ());
    client.done = false;
    client.surface.commit();

    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    let buffers = [
        buffer(
            device,
            tiled,
            manager,
            handle,
            size,
            Content::Pixels(&first),
        )?,
        buffer(
            device,
            tiled,
            manager,
            handle,
            size,
            Content::Pixels(&second),
        )?,
    ];

    let full = (0, 0, width as i32, height as i32);
    let quarter = (0, 0, width as i32 / 2, height as i32 / 2);

    for (buffer, damage) in [
        (&buffers[0], full),
        (&buffers[1], quarter),
        (&buffers[0], full),
    ] {
        client.surface.attach(Some(buffer), 0, 0);
        client
            .surface
            .damage(damage.0, damage.1, damage.2, damage.3);
        client.surface.frame(handle, ());
        client.done = false;
        queue.roundtrip(client)?;
        eprintln!("gpu ready");
        std::io::stdin().read_exact(&mut [0])?;
        let start = std::time::Instant::now();
        client.surface.commit();

        while !client.done {
            queue.blocking_dispatch(client)?;
        }

        eprintln!("gpu frame {:.3}", start.elapsed().as_secs_f64() * 1000.);
    }

    std::io::stdin().read_exact(&mut [0])?;
    Ok(())
}

fn profile(
    client: &mut Client,
    manager: &manager::ZwpLinuxDmabufV1,
    queue: &mut wayland_client::EventQueue<Client>,
    device: &Rc<Device>,
    modifier: Modifier,
) -> Result<()> {
    let width: u32 = std::env::var("WM_COPY_WIDTH")?.parse()?;
    let height: u32 = std::env::var("WM_COPY_HEIGHT")?.parse()?;
    let mut pixels = std::fs::read(std::env::var("WM_COPY_PIXELS")?)?;
    let handle = &queue.handle();
    let first = buffer(
        device,
        modifier,
        manager,
        handle,
        (width, height),
        Content::Pixels(&pixels),
    )?;

    // Toggle a selection over a photo. Everything outside its damage stays identical.
    for row in pixels
        .chunks_exact_mut(width as usize * 4)
        .take(height as usize / 4)
    {
        for pixel in row[..width as usize / 4 * 4].as_chunks_mut::<4>().0 {
            pixel[2] ^= 0x80;
        }
    }

    let second = buffer(
        device,
        modifier,
        manager,
        handle,
        (width, height),
        Content::Pixels(&pixels),
    )?;
    let buffers = [first, second];

    for frame in 0..101 {
        client.surface.attach(Some(&buffers[frame % 2]), 0, 0);
        let divisor = if frame == 0 { 1 } else { 4 };
        client
            .surface
            .damage(0, 0, width as i32 / divisor, height as i32 / divisor);
        client.surface.frame(handle, ());
        client.done = false;
        eprintln!("gpu ready");
        std::io::stdin().read_exact(&mut [0])?;
        let start = std::time::Instant::now();
        client.surface.commit();

        while !client.done {
            queue.blocking_dispatch(client)?;
        }

        eprintln!("gpu frame {:.3}", start.elapsed().as_secs_f64() * 1000.);
    }

    std::io::stdin().read_exact(&mut [0])?;
    Ok(())
}
