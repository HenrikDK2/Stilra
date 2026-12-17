use super::*;
use std::io::BufRead;
use std::os::unix::fs::FileExt;

/// The main window pool; `sealed-pool` selects a size-sealed memfd.
pub fn pool_file() -> Result<std::fs::File, Box<dyn std::error::Error>> {
    if std::env::args().nth(3).as_deref() == Some("sealed-pool") {
        return Ok(stilra_sys::memory::OutputMemory::wayland_pool(320 * 240 * 4)?.1);
    }

    Ok(super::harness::shm_file(320 * 240 * 4)?)
}

pub fn patch_mode() -> bool {
    matches!(
        std::env::args().nth(2).as_deref(),
        Some("patch" | "tiled-patch")
    )
}

pub fn setup_layer(
    globals: &wayland_client::globals::GlobalList,
    surface: &wl_surface::WlSurface,
    queue_handle: &QueueHandle<Client>,
) -> Result<layer::ZwlrLayerSurfaceV1, Box<dyn std::error::Error>> {
    let shell = globals.bind::<shell::ZwlrLayerShellV1, _, _>(queue_handle, 1..=4, ())?;

    if std::env::args().nth(2).as_deref() == Some("rail") {
        let role = shell.get_layer_surface(
            surface,
            None,
            shell::Layer::Top,
            "rail".into(),
            queue_handle,
            (),
        );
        role.set_size(48, 0);
        role.set_anchor(layer::Anchor::Left | layer::Anchor::Top | layer::Anchor::Bottom);
        role.set_margin(0, 0, 0, 8);
        role.set_exclusive_zone(72);
        role.set_keyboard_interactivity(layer::KeyboardInteractivity::OnDemand);
        Ok(role)
    } else if patch_mode() {
        let role = shell.get_layer_surface(
            surface,
            None,
            shell::Layer::Background,
            "edge".into(),
            queue_handle,
            (),
        );
        role.set_size(320, 240);
        Ok(role)
    } else {
        let namespace = std::env::args()
            .nth(2)
            .filter(|mode| mode == "notifications")
            .unwrap_or_else(|| "flow".into());
        let role = shell.get_layer_surface(
            surface,
            None,
            shell::Layer::Overlay,
            namespace,
            queue_handle,
            (),
        );
        role.set_size(40, 40);
        role.set_keyboard_interactivity(layer::KeyboardInteractivity::Exclusive);
        Ok(role)
    }
}

pub fn patches(
    client: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    file: &std::fs::File,
    pool: &wl_shm_pool::WlShmPool,
) -> Result<(), Box<dyn std::error::Error>> {
    let size = 320 * 240 * 4;
    let mut image = vec![0; size];
    file.read_exact_at(&mut image, 0)?;
    file.set_len((2 * size) as u64)?;
    pool.resize((2 * size) as i32);
    let next = pool.create_buffer(
        size as i32,
        320,
        240,
        1280,
        wl_shm::Format::Xrgb8888,
        &queue.handle(),
        (),
    );
    let slots = [client.buffer.clone(), next];
    let mut current = 0;
    eprintln!("background ready");

    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let recommit = line == "recommit";

        if line == "check-held" {
            queue.roundtrip(client)?;
            assert_eq!(client.busy, [slots[current].clone()]);
            eprintln!("current held, previous released");
            continue;
        }

        current ^= 1;
        assert!(!client.busy.contains(&slots[current]));

        let (x, y, w, h) = if recommit {
            (0, 0, 320, 240)
        } else {
            let fields: Vec<i32> = line
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()?;
            // Gray level, or red green blue; bytes are blue, green, red, unused.
            let (x, y, w, h, [blue, green, red, unused]) = match fields[..] {
                [x, y, w, h, gray] => (x, y, w, h, [gray; 4]),
                [x, y, w, h, red, green, blue] => (x, y, w, h, [blue, green, red, 255]),
                _ => return Err("expected x y width height color|red green blue".into()),
            };

            for row in y..y + h {
                let start = ((row * 320 + x) * 4) as usize;

                for pixel in image[start..start + w as usize * 4].as_chunks_mut::<4>().0 {
                    *pixel = [blue as u8, green as u8, red as u8, unused as u8];
                }
            }

            file.write_all_at(&image, (size * current) as u64)?;
            (x, y, w, h)
        };
        client.busy.push(slots[current].clone());
        client.surface.attach(Some(&slots[current]), 0, 0);
        client.surface.damage(x, y, w, h);
        client.surface.frame(&queue.handle(), ());
        client.surface.commit();
        client.done = false;

        while !client.done {
            queue.blocking_dispatch(client)?;
        }

        eprintln!("patch shown");
    }

    Ok(())
}

pub fn buffer_format(file: &std::fs::File) -> std::io::Result<wl_shm::Format> {
    Ok(if std::env::args().nth(2).as_deref() == Some("alpha") {
        file.write_all_at(&[20, 40, 60, 128], 320 * 4 + 4)?;
        let mut ramp = [0; 320 * 4];

        for (x, p) in ramp.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let a = x as u8;
            *p = [a.wrapping_mul(3), a.wrapping_mul(5), 255 - a, a];
        }

        file.write_all_at(&ramp, 2 * 320 * 4)?;
        wl_shm::Format::Argb8888
    } else if std::env::args().nth(2).as_deref() == Some("fullscreen-initial") {
        let row = [[95, 95, 95, 255]; 320];

        for y in 0..240 {
            file.write_all_at(row.as_flattened(), y * 1280)?;
        }

        wl_shm::Format::Argb8888
    } else if alpha(file)? {
        wl_shm::Format::Argb8888
    } else {
        wl_shm::Format::Xrgb8888
    })
}

fn alpha(file: &std::fs::File) -> std::io::Result<bool> {
    if std::env::args().nth(2).as_deref() == Some("solid-glass") {
        let row = [[36, 36, 36, 255]; 320];

        for y in 0..240 {
            file.write_all_at(row.as_flattened(), y * 1280)?;
        }

        return Ok(true);
    }

    if std::env::args().nth(2).as_deref() != Some("glass-alpha") {
        return Ok(false);
    }

    let mut row = [[0; 4]; 320];
    row[32..64].fill([16, 24, 32, 128]);
    row[160..].fill([61, 61, 61, 255]);

    for y in 0..240 {
        file.write_all_at(row.as_flattened(), y * 1280)?;
    }

    Ok(true)
}

pub fn region(
    comp: &wl_compositor::WlCompositor,
    state: &wl_surface::WlSurface,
    queue_handle: &QueueHandle<Client>,
) {
    if std::env::args().nth(2).as_deref() == Some("fullscreen-initial") {
        let r = comp.create_region(queue_handle, ());
        r.add(0, 0, 160, 240);
        r.add(160, 0, 160, 180);

        let height = if std::env::args().nth(3).as_deref() == Some("region-gap") {
            59
        } else {
            60
        };
        r.add(160, 180, 160, height);
        state.set_opaque_region(Some(&r));
        r.destroy();
    } else if std::env::args().nth(2).as_deref() == Some("glass-alpha") {
        let r = comp.create_region(queue_handle, ());
        r.add(160, 0, 160, 240);
        state.set_opaque_region(Some(&r));
        r.destroy();
    }
}
delegate_noop!(Client: ignore wayland_client::protocol::wl_region::WlRegion);
