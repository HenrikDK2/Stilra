//! `proto-cursor-surface`: sets client cursor surfaces with `wl_pointer.set_cursor`.
//! After pointer focus it commits a 4x3 red sprite, then sets it with hotspot 1,2
//! (prints `cursor set`). Each line on stdin picks the next step and prints its name:
//! `grow` commits a 6x6 blue buffer on the same surface, `scale` commits an 8x8
//! green buffer with buffer scale 2, `hide` sets a null surface.
use super::protocols_client::{Probe, map_window};
use super::*;
use std::io::BufRead;

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

const RED: u32 = 0xffff_0000;
const BLUE: u32 = 0xff00_00ff;
const GREEN: u32 = 0xff00_ff00;

pub(super) fn run(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let pointer = seat.get_pointer(q, ());
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let _window = map_window(globals, queue, probe)?;
    eprintln!("cursor ready");

    let serial = loop {
        if let Some(serial) = probe.entered {
            break serial;
        }

        queue.blocking_dispatch(probe)?;
    };

    let cursor = compositor.create_surface(q, ());
    let mut keep = Vec::new();
    let mut show = |size: (u32, u32),
                    pixel: u32,
                    scale: i32,
                    queue: &mut Queue,
                    probe: &mut Probe|
     -> Result<(), Error> {
        let format = wl_shm::Format::Argb8888;
        let (buffer, file) = harness::solid_buffer(globals, q, size.0, size.1, format, pixel)?;
        cursor.set_buffer_scale(scale);
        cursor.attach(Some(&buffer), 0, 0);
        cursor.damage_buffer(0, 0, size.0 as i32, size.1 as i32);
        cursor.commit();
        keep.push((buffer, file));

        queue.roundtrip(probe)?;

        Ok(())
    };

    // Commit first, then set: the pixels are known when the request arrives.
    show((4, 3), RED, 1, queue, probe)?;
    pointer.set_cursor(serial, Some(&cursor), 1, 2);
    queue.roundtrip(probe)?;
    eprintln!("cursor set");

    for step in std::io::stdin().lock().lines() {
        match step?.as_str() {
            "grow" => show((6, 6), BLUE, 1, queue, probe)?,
            "scale" => show((8, 8), GREEN, 2, queue, probe)?,
            "hide" => pointer.set_cursor(serial, None, 0, 0),
            other => return Err(format!("unknown step {other}").into()),
        }

        queue.roundtrip(probe)?;
        eprintln!("cursor step done");
    }

    Ok(())
}
