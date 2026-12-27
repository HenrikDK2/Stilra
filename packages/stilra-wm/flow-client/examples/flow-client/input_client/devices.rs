use super::*;
use wayland_client::{Proxy, globals::GlobalList};
use wl_seat::Capability;

impl Dispatch<wl_seat::WlSeat, ()> for Logger {
    fn event(
        state: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event {
            state.capabilities = Some(Capability::from_bits_truncate(u32::from(capabilities)));
        }
    }
}

pub(super) fn bind(
    globals: &GlobalList,
    handle: &QueueHandle<Logger>,
    seat: &wl_seat::WlSeat,
    capabilities: Capability,
) {
    if capabilities.contains(Capability::Touch) {
        seat.get_touch(handle, ());
    }

    if let Err(error) = tablet::bind(globals, handle, seat) {
        eprintln!("tablet unavailable: {error}");
    }

    if !capabilities.contains(Capability::Pointer) {
        return;
    }

    let pointer = seat.get_pointer(handle, ());
    if let Ok(relative) =
        globals.bind::<relative_manager::ZwpRelativePointerManagerV1, _, _>(handle, 1..=1, ())
    {
        relative.get_relative_pointer(&pointer, handle, ());
    }

    if let Ok(gestures) = globals.bind::<gestures::ZwpPointerGesturesV1, _, _>(handle, 1..=3, ()) {
        bind_gestures(&gestures, &pointer, handle);
    }
}

fn bind_gestures(
    gestures: &gestures::ZwpPointerGesturesV1,
    pointer: &wl_pointer::WlPointer,
    handle: &QueueHandle<Logger>,
) {
    gestures.get_swipe_gesture(pointer, handle, ());
    gestures.get_pinch_gesture(pointer, handle, ());
    if gestures.version() >= 3 {
        gestures.get_hold_gesture(pointer, handle, ());
    }
}

#[test]
fn older_gestures_and_missing_seat_capabilities() {
    use std::{io::Read, os::unix::net::UnixStream};
    struct Registry;
    delegate_noop!(Registry: ignore wl_registry::WlRegistry);

    for version in 1..=3 {
        let (client, mut server) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(client).unwrap();
        let queue = conn.new_event_queue::<Logger>();
        let handle = &queue.handle();
        let registry_queue = conn.new_event_queue::<Registry>();
        let registry = conn.display().get_registry(&registry_queue.handle(), ());
        let seat: wl_seat::WlSeat = registry.bind(1, 5, handle, ());
        let pointer = seat.get_pointer(handle, ());
        let gestures = registry.bind(2, version, handle, ());
        let mut logger = Logger::default();
        for flags in [Capability::empty(), Capability::Touch, Capability::Pointer] {
            let event = wl_seat::Event::Capabilities {
                capabilities: wayland_client::WEnum::Value(flags),
            };
            Logger::event(&mut logger, &seat, event, &(), &conn, handle);
            assert_eq!(logger.capabilities, Some(flags));
        }

        bind_gestures(&gestures, &pointer, handle);
        conn.flush().unwrap();
        let gesture_id = gestures.id().protocol_id();
        drop((conn, queue, registry_queue));
        let mut bytes = Vec::new();
        server.read_to_end(&mut bytes).unwrap();
        let mut messages = bytes.as_slice();
        let mut opcodes = Vec::new();
        while !messages.is_empty() {
            let id = u32::from_ne_bytes(messages[..4].try_into().unwrap());
            let header = u32::from_ne_bytes(messages[4..8].try_into().unwrap());
            if id == gesture_id {
                opcodes.push(header as u16);
            }

            messages = &messages[(header >> 16) as usize..];
        }

        let expected = if version < 3 {
            &[0, 1][..]
        } else {
            &[0, 1, 3][..]
        };

        assert_eq!(opcodes, expected);
    }
}
