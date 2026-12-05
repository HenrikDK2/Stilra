//! A translucent layer surface with an `ext_background_effect_v1` blur region,
//! driven by stdin commands. Each command prints `blur applied` once the
//! compositor has processed it.
use super::*;
use std::io::BufRead;
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1 as manager, ext_background_effect_surface_v1 as effect,
};

const SIZE: usize = 100;

struct Glass {
    configured: bool,
}

delegate_noop!(Glass: ignore wl_compositor::WlCompositor);
delegate_noop!(Glass: ignore wl_shm::WlShm);
delegate_noop!(Glass: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Glass: ignore wl_buffer::WlBuffer);
delegate_noop!(Glass: ignore wl_surface::WlSurface);
delegate_noop!(Glass: ignore wl_region::WlRegion);
delegate_noop!(Glass: ignore shell::ZwlrLayerShellV1);
delegate_noop!(Glass: ignore effect::ExtBackgroundEffectSurfaceV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Glass {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<manager::ExtBackgroundEffectManagerV1, ()> for Glass {
    fn event(
        _: &mut Self,
        _: &manager::ExtBackgroundEffectManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Capabilities { flags } = event {
            eprintln!("capabilities {}", u32::from(flags));
        }
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for Glass {
    fn event(
        glass: &mut Self,
        role: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let layer::Event::Configure { serial, .. } = event {
            role.ack_configure(serial);
            glass.configured = true;
        }
    }
}

/// Transparent glass with one opaque patch inside the first blur region and
/// one outside it, so both composites are visible next to the blur.
fn glass_pixels() -> Vec<u8> {
    let mut pixels = vec![0; SIZE * SIZE * 4];

    for (x, y, width, height, gray) in [(30, 30, 10, 10, 90), (92, 40, 6, 6, 200)] {
        for row in y..y + height {
            for column in x..x + width {
                let at = (row * SIZE + column) * 4;
                pixels[at..at + 4].copy_from_slice(&[gray, gray, gray, 255]);
            }
        }
    }

    pixels
}

fn region(
    compositor: &wl_compositor::WlCompositor,
    rects: &[i32],
    queue: &QueueHandle<Glass>,
) -> wl_region::WlRegion {
    let region = compositor.create_region(queue, ());

    for rect in rects.as_chunks::<4>().0 {
        region.add(rect[0], rect[1], rect[2], rect[3]);
    }

    region
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Glass>(&connection)?;
    let handle = &queue.handle();
    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(handle, 1..=4, ())?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(handle, 1..=1, ())?;
    let shell = globals.bind::<shell::ZwlrLayerShellV1, _, _>(handle, 1..=4, ())?;
    let manager = globals.bind::<manager::ExtBackgroundEffectManagerV1, _, _>(handle, 1..=1, ())?;

    let surface = compositor.create_surface(handle, ());
    let role = shell.get_layer_surface(
        &surface,
        None,
        shell::Layer::Top,
        "glass".into(),
        handle,
        (),
    );
    role.set_size(SIZE as u32, SIZE as u32);
    role.set_anchor(layer::Anchor::Left | layer::Anchor::Top);
    role.set_margin(70, 0, 0, 110);
    let mut effect = Some(manager.get_background_effect(&surface, handle, ()));
    let mut glass = Glass { configured: false };
    surface.commit();

    while !glass.configured {
        queue.blocking_dispatch(&mut glass)?;
    }

    let mut file = super::harness::shm_file(SIZE * SIZE * 4)?;
    file.write_all(&glass_pixels())?;
    let pool = shm.create_pool(file.as_fd(), (SIZE * SIZE * 4) as i32, handle, ());
    let buffer = pool.create_buffer(
        0,
        SIZE as i32,
        SIZE as i32,
        (SIZE * 4) as i32,
        wl_shm::Format::Argb8888,
        handle,
        (),
    );
    let initial = region(&compositor, &[20, 20, 60, 60], handle);
    effect.as_ref().unwrap().set_blur_region(Some(&initial));
    initial.destroy();
    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, SIZE as i32, SIZE as i32);
    surface.commit();
    queue.roundtrip(&mut glass)?;
    eprintln!("blur ready");

    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let mut words = line.split_whitespace();
        let command = words.next().unwrap_or_default();
        let numbers: Vec<i32> = words.map(str::parse).collect::<Result<_, _>>()?;

        match command {
            "region" | "pending" => {
                let set = region(&compositor, &numbers, handle);
                effect.as_ref().unwrap().set_blur_region(Some(&set));
                set.destroy();

                if command == "region" {
                    surface.commit();
                }
            }
            "none" => {
                effect.as_ref().unwrap().set_blur_region(None);
                surface.commit();
            }
            "destroy" => {
                effect.take().unwrap().destroy();
                surface.commit();
            }
            "recreate" => effect = Some(manager.get_background_effect(&surface, handle, ())),
            "commit" => surface.commit(),
            "damage" => {
                surface.attach(Some(&buffer), 0, 0);
                surface.damage(0, 0, SIZE as i32, SIZE as i32);
                surface.commit();
            }
            "duplicate" => {
                manager.get_background_effect(&surface, handle, ());

                if let Err(error) = queue.roundtrip(&mut glass) {
                    eprintln!("protocol error {error}");
                    return Ok(());
                }
            }
            _ => return Err(format!("unknown command {command}").into()),
        }

        queue.roundtrip(&mut glass)?;
        eprintln!("blur applied");
    }

    Ok(())
}
