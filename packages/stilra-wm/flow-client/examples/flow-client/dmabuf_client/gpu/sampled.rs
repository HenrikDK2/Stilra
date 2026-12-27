//! Patterned native DMA-BUF sources for tiled hardware and LINEAR software drivers.

use super::*;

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

/// Commits a full pattern, a changed quarter, then the first buffer again.
/// LINEAR mode requires native export/copy support; the hardware mode keeps its
/// non-LINEAR selection and reports "gpu skip" when no tiled modifier exists.
pub(super) fn exercise(
    mode: &str,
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
    harness::image_bytes(width as i32, height as i32)?;
    if width < 2 || height < 2 {
        return Err("empty sampled rectangle".into());
    }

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

    let Some(sampled) = select(mode, device, linear, (width, height))? else {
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
            sampled,
            manager,
            handle,
            size,
            Content::Pixels(&first),
        )?,
        buffer(
            device,
            sampled,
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

fn select(
    mode: &str,
    device: &Rc<Device>,
    linear: Modifier,
    (width, height): (u32, u32),
) -> Result<Option<Modifier>> {
    let accepted: Vec<u64> = device
        .copy_modifiers(Format::AR24)?
        .iter()
        .map(|modifier| modifier.value)
        .collect();

    if mode == "dma-gpu-sampled-linear" {
        if !accepted.contains(&linear.value) {
            return Err("LINEAR dma-buf GPU readback is unavailable".into());
        }

        return Ok(Some(linear));
    }

    let exports = |modifier: &Modifier| {
        modifier.value != 0
            && accepted.contains(&modifier.value)
            && export_image(device, *modifier, width, height, Content::Solid([0.; 4])).is_ok()
    };

    Ok(device.modifiers(Format::AR24)?.into_iter().find(exports))
}
