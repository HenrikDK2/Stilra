//! A translucent layer surface with an `ext_background_effect_v1` blur region,
//! driven by stdin commands. Each command prints `blur applied` once the
//! compositor has processed it.
use super::*;
use std::io::BufRead;
use stilra_wlclient::{ignore_registry, noop_core};
use wayland_client::Proxy;
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1 as manager, ext_background_effect_surface_v1 as effect,
};

use stilra_protocols::client::blur as kde;

use kde::{org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager};

const SIZE: usize = 100;

struct Glass {
    configured: bool,
}

noop_core!(
    Glass: wl_compositor::WlCompositor, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_buffer::WlBuffer,
    wl_surface::WlSurface, wl_region::WlRegion, shell::ZwlrLayerShellV1, OrgKdeKwinBlur,
    OrgKdeKwinBlurManager, effect::ExtBackgroundEffectSurfaceV1
);

ignore_registry!(Glass);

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

fn commit_glass(surface: &wl_surface::WlSurface, buffer: &wl_buffer::WlBuffer) {
    surface.attach(Some(buffer), 0, 0);
    surface.damage(0, 0, SIZE as i32, SIZE as i32);
    surface.commit();
}

pub fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (connection, globals, mut queue) = harness::connect::<Glass>()?;
    let handle = &queue.handle();
    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(handle, 1..=4, ())?;
    let shell = globals.bind::<shell::ZwlrLayerShellV1, _, _>(handle, 1..=4, ())?;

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

    if mode == "dual-blur" {
        role.set_anchor(layer::Anchor::Top);
        role.set_margin(70, 0, 0, 0);
        role.set_exclusive_zone(-1);
    } else {
        role.set_anchor(layer::Anchor::Left | layer::Anchor::Top);
        role.set_margin(70, 0, 0, 110);
    }

    let mut glass = Glass { configured: false };
    surface.commit();

    while !glass.configured {
        queue.blocking_dispatch(&mut glass)?;
    }

    let mut file = super::harness::shm_file(SIZE * SIZE * 4)?;
    file.write_all(&glass_pixels())?;
    let format = wl_shm::Format::Argb8888;
    let size = SIZE as u32;
    let buffer = super::harness::file_buffer(&globals, handle, &file, size, size, format)?;

    if mode == "kde-blur" {
        return run_kde(
            &globals,
            &mut queue,
            &mut glass,
            &compositor,
            &surface,
            &buffer,
        );
    }

    let manager = globals.bind::<manager::ExtBackgroundEffectManagerV1, _, _>(handle, 1..=1, ())?;
    let mut effect = Some(manager.get_background_effect(&surface, handle, ()));
    let initial = region(&compositor, &[20, 20, 60, 60], handle);
    effect.as_ref().unwrap().set_blur_region(Some(&initial));
    initial.destroy();

    if mode == "dual-blur" {
        let manager = globals.bind::<OrgKdeKwinBlurManager, _, _>(handle, 1..=1, ())?;
        let competing = manager.create(&surface, handle, ());
        let region = region(&compositor, &[0, 0, 1, 1], handle);
        competing.set_region(Some(&region));
        region.destroy();
        competing.commit();
    }

    commit_glass(&surface, &buffer);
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
            "damage" => commit_glass(&surface, &buffer),
            "duplicate" => {
                manager.get_background_effect(&surface, handle, ());

                return verify_duplicate(
                    &connection,
                    &mut queue,
                    &mut glass,
                    manager.id().protocol_id(),
                );
            }
            _ => return Err(format!("unknown command {command}").into()),
        }

        queue.roundtrip(&mut glass)?;
        eprintln!("blur applied");
    }

    Ok(())
}

fn run_kde(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Glass>,
    glass: &mut Glass,
    compositor: &wl_compositor::WlCompositor,
    surface: &wl_surface::WlSurface,
    buffer: &wl_buffer::WlBuffer,
) -> Result<(), Box<dyn std::error::Error>> {
    let handle = queue.handle();
    let manager = globals.bind::<OrgKdeKwinBlurManager, _, _>(&handle, 1..=1, ())?;
    let blur = manager.create(surface, &handle, ());
    let initial = region(compositor, &[20, 20, 60, 60], &handle);
    blur.set_region(Some(&initial));
    initial.destroy();
    blur.commit();
    commit_glass(surface, buffer);
    queue.roundtrip(glass)?;
    eprintln!("blur ready");

    for command in std::io::stdin().lock().lines() {
        match command?.as_str() {
            "stage-full" => blur.set_region(None),
            "blur-commit" => blur.commit(),
            "surface-commit" => surface.commit(),
            "unset" => {
                manager.unset(surface);
                blur.release();
                surface.commit();
            }
            command => return Err(format!("unknown command {command}").into()),
        }

        queue.roundtrip(glass)?;
        eprintln!("blur applied");
    }

    Ok(())
}

fn verify_duplicate(
    connection: &Connection,
    queue: &mut wayland_client::EventQueue<Glass>,
    glass: &mut Glass,
    manager: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let Err(failure) = queue.roundtrip(glass) else {
        return Err("duplicate effect accepted".into());
    };

    if !duplicate_error(connection.protocol_error().as_ref(), manager) {
        return Err(failure.into());
    }

    eprintln!("protocol error {failure}");
    Ok(())
}

fn duplicate_error(
    error: Option<&wayland_client::backend::protocol::ProtocolError>,
    id: u32,
) -> bool {
    error.is_some_and(|error| {
        error.object_id == id
            && error.object_interface == "ext_background_effect_manager_v1"
            && error.code == manager::Error::BackgroundEffectExists as u32
    })
}

#[test]
fn duplicate_must_fail_on_the_requested_manager() {
    let mut error = wayland_client::backend::protocol::ProtocolError {
        object_id: 3,
        object_interface: "ext_background_effect_manager_v1".into(),
        code: manager::Error::BackgroundEffectExists as u32,
        message: String::new(),
    };
    assert!(!duplicate_error(None, 3));
    assert!(duplicate_error(Some(&error), 3));
    assert!(!duplicate_error(Some(&error), 4));
    error.code += 1;
    assert!(!duplicate_error(Some(&error), 3));
    error.code -= 1;
    error.object_interface = "wl_display".into();
    assert!(!duplicate_error(Some(&error), 3));
}
