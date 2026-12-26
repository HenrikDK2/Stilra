use super::*;
use wayland_client::Proxy;

#[test]
fn narrow_and_unspecified_dimensions_are_handled_independently() {
    assert_eq!(extent((0, 0), false), (80, 64));
    assert_eq!(extent((0, 15), true), (60, 1));
    assert_eq!(extent((1, 20), true), (1, 1));
    assert_eq!(extent((321, 241), true), (300, 220));
}

#[test]
fn resizes_keep_only_current_or_busy_buffers() {
    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue::<Window>();
    let handle = &queue.handle();
    let shm = harness::test_shm(&conn, handle);
    let mut slots = Vec::new();
    for width in 1..=32 {
        let file = harness::shm_file(width as usize * 4).unwrap();
        let buffer =
            harness::packed_buffer(&shm, handle, &file, width, 1, wl_shm::Format::Argb8888)
                .unwrap();
        let size = (width as i32, 1);
        slots.push(Slot {
            buffer,
            size,
            busy: width == 1,
            _memory: Box::new(file),
        });
        retire(&mut slots, size);
        assert!(slots.len() <= 2);
    }

    assert_eq!(slots.len(), 2);
    let first = slots[0].buffer.clone();
    assert!(first.is_alive());
    slots[0].busy = false;
    retire(&mut slots, (32, 1));
    assert!(!first.is_alive());
    assert_eq!(slots.len(), 1);
    assert!(slots[0].buffer.is_alive());
}
