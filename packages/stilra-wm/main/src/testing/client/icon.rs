//! Icon replacement over a Wayland socket, including destroy before sync.
use super::{Client, Handlers, solid_buffer};
use crate::testing::PassHarness;
use stilra_wlclient::noop_core;
use wayland_protocols::xdg::toplevel_icon::v1::client::{
    xdg_toplevel_icon_manager_v1, xdg_toplevel_icon_v1 as icon,
};

pub(super) type Manager = xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1;
noop_core!(Handlers: Manager, icon::XdgToplevelIconV1);

#[stilra_unit::test]
fn oversized_square_icon_preserves_previous_and_next_images() {
    // The upstream TIDAL Hi-Fi window icon is 786 px square.
    const LARGE: i32 = 786;

    let (mut wm, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    wm.dispatch_and_flush();
    client.dispatch().unwrap();
    let window = client.create_window("icon-update", 0);
    let top = client.window(window).toplevel.clone();
    let surface = client.window(window).surface.clone();
    let qh = client.queue.handle();
    let icons = client.handlers.icons.clone().unwrap();
    let shm = client.handlers.shm.clone().unwrap();
    let (mut display, mut state) = wm.into_parts();

    for (sizes, expected) in [
        (&[LARGE][..], None),
        (&[LARGE, 32, LARGE], Some(32)),
        (&[LARGE], Some(32)),
        (&[64], Some(64)),
        (&[], None),
    ] {
        let icon = icons.create_icon(&qh, ());
        let mut buffers = Vec::new();
        for &side in sizes {
            let buffer = solid_buffer(&shm, &qh, (side, side), 0x123456).unwrap();
            // Reuse a single oversized buffer at enough scales to exhaust
            // the copy budget if cheap metadata rejections counted.
            if side == LARGE {
                for scale in 1..=8 {
                    icon.add_buffer(&buffer, scale);
                }
            } else {
                icon.add_buffer(&buffer, 2);
            }
            buffers.push(buffer);
        }
        icons.set_icon(&top, Some(&icon));
        icon.destroy();
        for buffer in buffers {
            buffer.destroy();
        }
        surface.commit();

        let sync = client.sync();
        client.dispatch().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        state.flush_client_events(&mut display).unwrap();
        client
            .dispatch()
            .expect("an unsupported icon must not disconnect the application");
        assert!(client.synced(sync));

        let current = state.shell.icons.get(state.surfaces[0].id);
        let images = current.map_or(&[][..], |icon| icon.images.as_slice());
        assert_eq!(images.len(), usize::from(expected.is_some()));
        if let Some(size) = expected {
            let image = &images[0];
            assert_eq!((image.size, image.scale), (size, 2));
            assert_eq!(image.pixels, vec![0xff12_3456; (size * size) as usize]);
        }
    }

    // Oversized squares are valid protocol input. Rectangles are not.
    let bad = icons.create_icon(&qh, ());
    let buffer = solid_buffer(&shm, &qh, (64, 32), 0).unwrap();
    bad.add_buffer(&buffer, 1);
    client.dispatch().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    state.flush_client_events(&mut display).unwrap();
    assert!(client.dispatch().is_err());
    let error = client.connection.protocol_error().unwrap();
    assert_eq!(error.code, icon::Error::InvalidBuffer as u32);
}

#[stilra_unit::test]
fn failed_icon_reads_consume_the_copy_budget() {
    use std::os::fd::AsFd;
    use wayland_client::protocol::wl_shm::Format;

    let (mut wm, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    wm.dispatch_and_flush();
    client.dispatch().unwrap();
    let window = client.create_window("icon-read-limit", 0);
    let qh = client.queue.handle();
    let icons = client.handlers.icons.clone().unwrap();
    let shm = client.handlers.shm.clone().unwrap();
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(4).unwrap();
    let pool = shm.create_pool(file.as_fd(), 4, &qh, ());
    let truncated = pool.create_buffer(0, 1, 1, 4, Format::Xrgb8888, &qh, ());
    pool.destroy();
    client.dispatch().unwrap();
    wm.dispatch_and_flush();
    file.set_len(0).unwrap();

    let icon = icons.create_icon(&qh, ());
    icon.add_buffer(&truncated, 1);
    let valid = solid_buffer(&shm, &qh, (16, 16), 0x123456).unwrap();
    for scale in 1..=8 {
        icon.add_buffer(&valid, scale);
    }
    icons.set_icon(&client.window(window).toplevel, Some(&icon));
    icon.destroy();
    client.window(window).surface.commit();
    client.dispatch().unwrap();
    wm.dispatch_and_flush();
    client.dispatch().unwrap();
    let id = wm.surface_id(0);
    let (_, state) = wm.into_parts();
    assert_eq!(state.shell.icons.get(id).unwrap().images.len(), 7);
}

#[stilra_unit::test]
fn an_image_of_the_same_size_and_scale_replaces_the_one_before() {
    let (mut wm, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    wm.dispatch_and_flush();
    client.dispatch().unwrap();
    let window = client.create_window("icon-replace", 0);
    let qh = client.queue.handle();
    let icons = client.handlers.icons.clone().unwrap();
    let shm = client.handlers.shm.clone().unwrap();

    let icon = icons.create_icon(&qh, ());
    // 128 and 96 pixels are both stored smaller, and stay two images.
    for (side, color, scale) in [
        (32, 0x11_1111, 1),
        (128, 0x22_2222, 1),
        (96, 0x33_3333, 1),
        (32, 0x44_4444, 2),
        (32, 0x55_5555, 1),
    ] {
        let buffer = solid_buffer(&shm, &qh, (side, side), color).unwrap();
        icon.add_buffer(&buffer, scale);
    }
    icons.set_icon(&client.window(window).toplevel, Some(&icon));
    client.dispatch().unwrap();
    wm.dispatch_and_flush();
    client.dispatch().unwrap();

    let id = wm.surface_id(0);
    let (_, state) = wm.into_parts();
    let images: Vec<_> = state
        .shell
        .icons
        .get(id)
        .unwrap()
        .images
        .iter()
        .map(|image| (image.size, image.scale, image.pixels[0]))
        .collect();
    assert_eq!(
        images,
        [
            (32, 1, 0xff55_5555),
            (64, 1, 0xff22_2222),
            (64, 1, 0xff33_3333),
            (32, 2, 0xff44_4444),
        ]
    );
}
