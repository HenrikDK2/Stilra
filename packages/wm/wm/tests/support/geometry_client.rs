//! `proto-geometry`: a client-side-decorated toplevel with a drop shadow. The
//! 100x100 buffer is gray 95 (shadow) around an 80x80 gray 200 window at 10,10,
//! announced with `xdg_surface.set_window_geometry`; min and max size are 80x80,
//! so the window floats. Prints `geometry ready` after the first commit, then
//! `pointer enter|motion <x> <y>` (surface-local, two decimals) and `pointer leave`.
use super::protocols_client::Probe;
use super::*;
use std::os::unix::fs::FileExt;

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

const SIDE: i32 = 100;
const SHADOW: i32 = 10;
const WINDOW: i32 = 80;
const SHADOW_GRAY: u8 = 95;
const WINDOW_GRAY: u8 = 200;

fn pixel(x: i32, y: i32) -> u8 {
    let inside = |v: i32| (SHADOW..SHADOW + WINDOW).contains(&v);

    if inside(x) && inside(y) {
        WINDOW_GRAY
    } else {
        SHADOW_GRAY
    }
}

pub(super) fn run(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    probe.pointer_trace = true;

    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    seat.get_pointer(q, ());
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=1, ())?;
    let surface = compositor.create_surface(q, ());
    let xdg = base.get_xdg_surface(&surface, q, ());
    let toplevel = xdg.get_toplevel(q, ());
    toplevel.set_min_size(WINDOW, WINDOW);
    toplevel.set_max_size(WINDOW, WINDOW);
    surface.commit();

    while !probe.configured {
        queue.blocking_dispatch(probe)?;
    }

    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);

    for y in 0..SIDE {
        for x in 0..SIDE {
            let gray = pixel(x, y);
            pixels.extend([gray, gray, gray, 255]);
        }
    }

    let file = harness::shm_file(pixels.len())?;
    file.write_all_at(&pixels, 0)?;
    let format = wl_shm::Format::Xrgb8888;
    let buffer = harness::file_buffer(globals, q, &file, SIDE as u32, SIDE as u32, format)?;

    xdg.set_window_geometry(SHADOW, SHADOW, WINDOW, WINDOW);
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, SIDE, SIDE);
    surface.commit();
    queue.roundtrip(probe)?;
    eprintln!("geometry ready");

    loop {
        queue.blocking_dispatch(probe)?;
    }
}
