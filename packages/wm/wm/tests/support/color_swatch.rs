//! `color-swatch-none|srgb R G B`: a solid 8-bit window, untagged or tagged sRGB,
//! for journeys that compare SDR content in HDR against SDR mode.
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

pub(super) fn run(
    mode: &str,
    globals: GlobalList,
    mut queue: EventQueue<Probe>,
    manager: manager::WpColorManagerV1,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let mut probe = Probe::default();
    let rgb: Vec<u8> = std::env::args()
        .skip(2)
        .take(3)
        .map(|word| word.parse())
        .collect::<Result<_, _>>()?;
    let [red, green, blue] = rgb[..] else {
        return Err("color-swatch needs R G B".into());
    };

    let comp = globals.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let base = globals.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
    let wl = comp.create_surface(q, ());
    let xdg = base.get_xdg_surface(&wl, q, ());
    let _top = xdg.get_toplevel(q, ());

    if mode == "color-swatch-srgb" {
        let creator = manager.create_parametric_creator(q, ());
        creator.set_tf_named(manager::TransferFunction::Srgb);
        creator.set_primaries_named(manager::Primaries::Srgb);
        let image = creator.create(q, ());
        queue.roundtrip(&mut probe)?;
        manager
            .get_surface(&wl, q, ())
            .set_image_description(&image, manager::RenderIntent::Perceptual);
    }

    wl.commit();

    while !probe.configured {
        queue.blocking_dispatch(&mut probe)?;
    }

    let mut file = crate::harness::shm_file((WIDTH * HEIGHT * 4) as usize)?;
    file.write_all(&[blue, green, red, 255].repeat((WIDTH * HEIGHT) as usize))?;
    let pool: wl_shm_pool::WlShmPool = shm.create_pool(file.as_fd(), WIDTH * HEIGHT * 4, q, ());
    let buffer = pool.create_buffer(0, WIDTH, HEIGHT, WIDTH * 4, wl_shm::Format::Xrgb8888, q, ());
    wl.attach(Some(&buffer), 0, 0);
    wl.damage(0, 0, WIDTH, HEIGHT);
    wl.commit();

    loop {
        queue.blocking_dispatch(&mut probe)?;
    }
}
