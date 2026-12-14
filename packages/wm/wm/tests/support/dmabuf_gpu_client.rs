use super::*;
use std::{os::fd::OwnedFd, rc::Rc};
use stilra_sys_vulkan::vk::{
    Device, Format, Modifier,
    external::producer::{Content, export_image, export_image_as},
};

#[path = "dmabuf_sampled_client.rs"]
mod sampled;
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

    if matches!(mode, "dma-gpu-sampled" | "dma-gpu-sampled-linear") {
        return sampled::exercise(mode, client, manager, queue, &dev, modifier);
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
