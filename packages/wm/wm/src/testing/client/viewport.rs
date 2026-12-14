//! A magnified client changing only a small part of a cropped image.

use super::{Client, Handlers, delegate_noop, wl_shm};
use crate::testing::PassHarness;
use std::os::fd::AsFd;
use stilra_sys::memory::OutputMemory;
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

pub(super) type Viewporter = wp_viewporter::WpViewporter;
delegate_noop!(Handlers: ignore Viewporter);
delegate_noop!(Handlers: ignore wp_viewport::WpViewport);

#[test]
fn magnified_pixel_update_matches_a_complete_repaint() {
    let (mut harness, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    client.dispatch().unwrap();
    let window = client.create_window("zoom", 0);
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    harness.map_toplevels(1);
    client.dispatch().unwrap();

    let surface = &client.window(window).surface;
    let queue = client.queue.handle();
    let viewporter = client.handlers.viewporter.as_ref().unwrap();
    let viewport = viewporter.get_viewport(surface, &queue, ());
    viewport.set_source(1., 1., 8., 8.);
    viewport.set_destination(64, 64);
    let shm = client.handlers.shm.as_ref().unwrap();
    let (mut display, mut state) = harness.into_parts();

    let mut paint = |pixel, partial| {
        let (mut memory, file) = OutputMemory::wayland_pool(400).unwrap();
        memory.fill_pixels(0, 100, 0xff00_0000);
        memory.fill_pixels(44, 1, pixel);
        let pool = shm.create_pool(file.as_fd(), 400, &queue, ());
        let buffer = pool.create_buffer(0, 10, 10, 40, wl_shm::Format::Xrgb8888, &queue, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        if partial {
            surface.damage_buffer(4, 4, 1, 1);
        } else {
            surface.damage_buffer(0, 0, 10, 10);
        }
        surface.commit();
        client.flush().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        let image = &state.surfaces[0];
        assert_eq!((image.image_w, image.image_h), (64, 64));
        image.pixels.to_vec()
    };

    let black = paint(0xff00_0000, false);
    let updated = paint(0xffff_ffff, true);
    let repainted = paint(0xffff_ffff, false);
    assert!(repainted != black);
    let mismatches = updated
        .as_chunks::<4>()
        .0
        .iter()
        .zip(repainted.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(mismatches, 0, "stale pixels around a magnified point");
}
