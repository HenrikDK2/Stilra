//! Cursors a client draws at twice the size and shrinks: GTK and SDL do it with a viewport.

use super::super::{Client, wl_shm};
use std::os::fd::AsFd;
use stilra_journey::testing::PassHarness;
use stilra_sys::memory::OutputMemory;
use wayland_client::protocol::wl_surface::WlSurface;
use wm::internals::commit::cursor_surface::CursorSurfaceStateOps as _;
use wm_input::cursor::Source;
use wm_lifecycle::pass::PassState as _;
use wm_output::scale::Scale;
use wm_state::State;

const WHITE: u32 = 0xffff_ffff;
const BLACK: u32 = 0xff00_0000;

/// The cursor shown at `scale` for a 48x32 buffer, white in its left half, that the client
/// set up with `geometry`.
fn shown(scale: Scale, geometry: impl FnOnce(&Client, &WlSurface)) -> (u32, u32, Vec<u32>) {
    let (harness, socket) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = Client::connect(socket).unwrap();
    let pump =
        |client: &mut Client, state: &mut State, display: &mut wayland_server::Display<State>| {
            for _ in 0..4 {
                client.dispatch().unwrap();
                display.dispatch_clients(state).unwrap();
                state.flush_client_events(display).unwrap();
            }
        };
    pump(&mut client, &mut state, &mut display);

    let queue = client.queue.handle();
    let surface = client
        .handlers
        .compositor
        .as_ref()
        .unwrap()
        .create_surface(&queue, ());
    let shm = client.handlers.shm.as_ref().unwrap();
    let (mut memory, file) = OutputMemory::wayland_pool(48 * 32 * 4).unwrap();
    memory.fill_pixels(0, 48 * 32, BLACK);
    for row in 0..32 {
        memory.fill_pixels(row * 48, 24, WHITE);
    }
    let pool = shm.create_pool(file.as_fd(), 48 * 32 * 4, &queue, ());
    let buffer = pool.create_buffer(0, 48, 32, 48 * 4, wl_shm::Format::Argb8888, &queue, ());
    geometry(&client, &surface);
    surface.attach(Some(&buffer), 0, 0);
    surface.commit();
    pump(&mut client, &mut state, &mut display);

    let object = state.surfaces[0].obj.clone();
    state.pointer.cursor.set_scale(scale);
    state.pointer.hover.over = Some(object.clone());
    state.pointer.cursor.source = Some(Source {
        surface: Some(object),
        hotspot: (0, 0),
    });
    state.apply_client_cursor();
    assert!(state.pointer.cursor.is_client());
    let image = state.pointer.cursor.image();
    (image.width, image.height, image.pixels.clone())
}

fn viewport(client: &Client, surface: &WlSurface, source: [f64; 4], size: (i32, i32)) {
    let viewporter = client.handlers.viewporter.as_ref().unwrap();
    let viewport = viewporter.get_viewport(surface, &client.queue.handle(), ());
    let [x, y, w, h] = source;
    viewport.set_source(x, y, w, h);
    viewport.set_destination(size.0, size.1);
}

#[stilra_unit::test]
fn a_viewport_sizes_the_cursor() {
    let whole = |client: &Client, surface: &WlSurface| {
        viewport(client, surface, [0., 0., 48., 32.], (24, 16));
    };
    let (width, height, pixels) = shown(Scale::ONE, whole);
    assert_eq!((width, height), (24, 16));
    assert_eq!((pixels[0], pixels[23]), (WHITE, BLACK));
    let (width, height, _) = shown(Scale::from_120(240), whole);
    assert_eq!((width, height), (48, 32));

    let (width, height, pixels) = shown(Scale::ONE, |client, surface| {
        viewport(client, surface, [24., 0., 24., 32.], (12, 16));
    });
    assert_eq!((width, height), (12, 16));
    assert!(pixels.iter().all(|&pixel| pixel == BLACK), "the crop");
}

#[stilra_unit::test]
fn a_buffer_scale_and_transform_place_the_cursor() {
    let (width, height, _) = shown(Scale::ONE, |_, surface| surface.set_buffer_scale(2));
    assert_eq!((width, height), (24, 16));
    // 48 is no multiple of 5: the cursor stays usable.
    let (width, height, _) = shown(Scale::ONE, |_, surface| surface.set_buffer_scale(5));
    assert_eq!((width, height), (10, 6));

    let (width, height, pixels) = shown(Scale::ONE, |_, surface| {
        surface.set_buffer_transform(wayland_client::protocol::wl_output::Transform::_180);
    });
    assert_eq!((width, height), (48, 32));
    assert_eq!((pixels[0], pixels[47]), (BLACK, WHITE));
}
