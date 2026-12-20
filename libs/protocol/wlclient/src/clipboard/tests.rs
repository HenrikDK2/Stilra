//! Normal selection delivery and cancellation on a private client queue.

use super::*;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::mpsc,
    thread,
    time::Duration,
};
use wayland_client::Proxy;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1::{
    self as wlr_source, ZwlrDataControlSourceV1 as WlrSource,
};

wayland_client::delegate_noop!(Copy: ignore wl_registry::WlRegistry);

fn send_event(
    state: &mut Copy,
    connection: &Connection,
    queue: &QueueHandle<Copy>,
    wlr: bool,
    fd: OwnedFd,
) -> [u32; 2] {
    let registry = connection.display().get_registry(queue, ());
    let (id, opcode) = if wlr {
        let manager: wlr::Manager = registry.bind(1, 2, queue, ());
        let source = manager.create_data_source(queue, ());
        <Copy as Dispatch<WlrSource, ()>>::event(
            state,
            &source,
            wlr_source::Event::Send {
                mime_type: "image/png".into(),
                fd,
            },
            &(),
            connection,
            queue,
        );
        (source.id(), wlr_source::EVT_CANCELLED_OPCODE)
    } else {
        let manager: ExtDataControlManagerV1 = registry.bind(1, 1, queue, ());
        let source = manager.create_data_source(queue, ());
        <Copy as Dispatch<ExtDataControlSourceV1, ()>>::event(
            state,
            &source,
            ext_data_control_source_v1::Event::Send {
                mime_type: "image/png".into(),
                fd,
            },
            &(),
            connection,
            queue,
        );
        (
            source.id(),
            ext_data_control_source_v1::EVT_CANCELLED_OPCODE,
        )
    };

    [id.protocol_id(), 8 << 16 | u32::from(opcode)]
}

fn complete_selection(wlr: bool) {
    let payload: Vec<_> = (0..1024 * 1024).map(|index| (index % 251) as u8).collect();
    let mut state = Copy::new(payload.clone()).unwrap();
    let retained = Arc::downgrade(&state.data);
    let (mut peer, socket) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(socket).unwrap();
    let queue = connection.new_event_queue::<Copy>();
    let (mut reader, writer) = UnixStream::pair().unwrap();
    let timeout = Some(Duration::from_secs(3));
    reader.set_read_timeout(timeout).unwrap();
    peer.set_read_timeout(timeout).unwrap();
    peer.set_write_timeout(timeout).unwrap();
    let (cancel, cancellation) = mpsc::channel::<[u32; 2]>();
    let receive = thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        let cancelled = cancellation.recv().unwrap();
        peer.write_all(cancelled.map(u32::to_ne_bytes).as_flattened())
            .unwrap();
        // Keep the peer alive until cancellation closes the client's connection.
        peer.read_to_end(&mut Vec::new()).unwrap();
        bytes
    });
    let cancelled = send_event(&mut state, &connection, &queue.handle(), wlr, writer.into());
    cancel.send(cancelled).unwrap();

    state.serve(Source::from_queue(connection, queue)).unwrap();

    assert_eq!(receive.join().unwrap(), payload);
    assert!(retained.upgrade().is_none());
}

#[test]
fn ext_selection_completes_and_releases_data_on_cancellation() {
    complete_selection(false);
}

#[test]
fn wlr_selection_completes_and_releases_data_on_cancellation() {
    complete_selection(true);
}

#[test]
fn queued_cancellation_finishes_before_the_next_wait() {
    let mut state = Copy::new(b"copied".to_vec()).unwrap();
    let (mut peer, socket) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(socket).unwrap();
    let queue = connection.new_event_queue::<Copy>();
    let (mut reader, writer) = io::pipe().unwrap();
    let cancelled = send_event(
        &mut state,
        &connection,
        &queue.handle(),
        false,
        writer.into(),
    );
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"copied");
    connection.flush().unwrap();
    peer.write_all(cancelled.map(u32::to_ne_bytes).as_flattened())
        .unwrap();
    queue.prepare_read().unwrap().read().unwrap();
    drop(peer);

    state.serve(Source::from_queue(connection, queue)).unwrap();
}
#[test]
fn queued_cancellation_drains_existing_paste() {
    let n = 1024 * 1024;
    let mut state = Copy::new(vec![5; n]).unwrap();
    let (mut peer, socket) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(socket).unwrap();
    let queue = connection.new_event_queue::<Copy>();
    let (mut reader, writer) = io::pipe().unwrap();
    let cancelled = send_event(
        &mut state,
        &connection,
        &queue.handle(),
        false,
        writer.into(),
    );
    connection.flush().unwrap();
    peer.write_all(cancelled.map(u32::to_ne_bytes).as_flattened())
        .unwrap();
    queue.prepare_read().unwrap().read().unwrap();
    let receive = thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        bytes.len()
    });
    state.serve(Source::from_queue(connection, queue)).unwrap();
    assert_eq!(receive.join().unwrap(), n);
}

#[test]
fn cancelled_clipboard_refuses_new_readers() {
    let mut state = Copy::new(b"ignored".to_vec()).unwrap();
    state.cancelled = true;
    let (mut reader, writer) = io::pipe().unwrap();
    state.paste(writer.into());
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
}

#[test]
fn abandoned_paste_does_not_keep_cancelled_clipboard_alive() {
    let mut state = Copy::new(vec![1; 1024 * 1024]).unwrap();
    state.transfers = state.transfers.with_timeout(Duration::from_millis(10));
    let (_reader, writer) = io::pipe().unwrap();
    state.paste(writer.into());
    assert!(state.transfers.pending());
    state.cancelled = true;
    let (_peer, socket) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(socket).unwrap();
    let queue = connection.new_event_queue::<Copy>();
    state.serve(Source::from_queue(connection, queue)).unwrap();
}
