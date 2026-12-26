//! HDR content-path clients for journeys.
//!
//! `color-levels L R`: a PQ/BT.2020 tagged 10-bit window, left half PQ code `L`, right half `R`.
//! `color-preferred`: prints `preferred min=<1e-4 nit> max=<nit> ref=<nit>` for the output's
//! description at start and after every `image_description_changed`.
use super::*;
use std::{io::Write, os::fd::AsFd};

use wayland_client::{
    EventQueue,
    globals::GlobalList,
    protocol::{wl_shm, wl_shm_pool},
};

use wayland_protocols::xdg::shell::client::xdg_wm_base;

const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;

pub(super) fn levels(
    _: &str,
    globals: GlobalList,
    mut queue: EventQueue<Probe>,
    manager: manager::WpColorManagerV1,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let mut probe = Probe::default();
    let codes: Vec<u32> = std::env::args()
        .skip(2)
        .map(|word| word.parse())
        .collect::<Result<_, _>>()?;
    let [left, right] = codes[..] else {
        return Err("color-levels needs L R".into());
    };

    let (left, right) = (pixel(left)?, pixel(right)?);
    let comp = globals.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let base = globals.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
    let wl = comp.create_surface(q, ());
    let xdg = base.get_xdg_surface(&wl, q, ());
    let _top = xdg.get_toplevel(q, ());
    let creator = manager.create_parametric_creator(q, ());
    creator.set_tf_named(manager::TransferFunction::St2084Pq);
    creator.set_primaries_named(manager::Primaries::Bt2020);
    let image = creator.create(q, ());
    probe.ready(&mut queue, &image)?;
    manager
        .get_surface(&wl, q, ())
        .set_image_description(&image, manager::RenderIntent::Perceptual);
    wl.commit();

    while !probe.configured {
        queue.blocking_dispatch(&mut probe)?;
    }

    let mut file = crate::harness::shm_file((WIDTH * HEIGHT * 4) as usize)?;
    let row: Vec<u8> = (0..WIDTH)
        .flat_map(|x| {
            let c = if x < WIDTH / 2 { left } else { right };
            c.to_le_bytes()
        })
        .collect();

    for _ in 0..HEIGHT {
        file.write_all(&row)?;
    }

    let pool: wl_shm_pool::WlShmPool = shm.create_pool(file.as_fd(), WIDTH * HEIGHT * 4, q, ());
    let buffer = pool.create_buffer(
        0,
        WIDTH,
        HEIGHT,
        WIDTH * 4,
        wl_shm::Format::Xrgb2101010,
        q,
        (),
    );
    wl.attach(Some(&buffer), 0, 0);
    wl.damage(0, 0, WIDTH, HEIGHT);
    wl.commit();

    loop {
        queue.blocking_dispatch(&mut probe)?;
    }
}

pub(super) fn preferred(
    _: &str,
    globals: GlobalList,
    mut queue: EventQueue<Probe>,
    manager: manager::WpColorManagerV1,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let mut probe = Probe::default();
    let out = globals.bind::<wl_output::WlOutput, _, _>(q, 1..=2, ())?;
    let color = manager.get_output(&out, q, ());
    let mut seen = 0;

    loop {
        let image = color.get_image_description(q, ());
        probe.ready(&mut queue, &image)?;
        image.get_information(q, ());
        image.destroy();
        probe.info.clear();

        while !matches!(probe.info.last(), Some(info::Event::Done)) {
            queue.blocking_dispatch(&mut probe)?;
        }

        for event in &probe.info {
            if let info::Event::Luminances {
                min_lum,
                max_lum,
                reference_lum,
            } = event
            {
                println!("preferred min={min_lum} max={max_lum} ref={reference_lum}");
            }
        }

        seen += 1;

        while probe.changed < seen {
            queue.blocking_dispatch(&mut probe)?;
        }
    }
}

fn pixel(code: u32) -> Result<u32, &'static str> {
    if code > 1023 {
        return Err("PQ code exceeds 10 bits");
    }
    Ok(3u32 << 30 | code << 20 | code << 10 | code)
}

#[test]
fn xr30_codes_and_color_modes_are_bounded() {
    assert_eq!(pixel(0), Ok(3 << 30));
    assert_eq!(pixel(1023), Ok(u32::MAX));
    assert!(pixel(1024).is_err());
    assert!(supported("color-patch-alpha"));
    assert!(!supported("color-swatch-invalid"));
    assert!(!supported("color-patch-invalid"));
    assert!(!supported("color-preferred-extra"));
}
