use super::dispatch_available;
use std::{
    io::{ErrorKind, Read},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::Arc,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, protocol::wl_callback};
use wayland_server::Display;

#[derive(Default)]
struct Probe {
    replies: usize,
}

impl Dispatch<wl_callback::WlCallback, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.replies += 1;
    }
}

fn client() -> (UnixStream, Connection, EventQueue<Probe>) {
    let (server, client) = UnixStream::pair().unwrap();
    server.set_nonblocking(true).unwrap();
    client.set_nonblocking(true).unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let queue = connection.new_event_queue();
    (server, connection, queue)
}

#[stilra_unit::test]
fn an_empty_read_leaves_requests_for_the_caller_to_flush() {
    let (mut server, connection, mut queue) = client();
    let mut probe = Probe::default();
    connection.display().sync(&queue.handle(), ());

    dispatch_available(&mut queue, &mut probe).unwrap();

    assert_eq!(probe.replies, 0);
    let error = server.read(&mut [0; 16]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
}

#[stilra_unit::test]
fn available_and_already_queued_events_are_dispatched() {
    let (server, connection, mut queue) = client();
    let mut display = Display::<()>::new().unwrap();
    display
        .handle()
        .insert_client(server, Arc::new(()))
        .unwrap();
    let mut probe = Probe::default();

    for (index, read_first) in [false, true].into_iter().enumerate() {
        connection.display().sync(&queue.handle(), ());
        queue.flush().unwrap();
        display.dispatch_clients(&mut ()).unwrap();
        display.flush_clients().unwrap();
        if read_first {
            queue.prepare_read().unwrap().read().unwrap();
        }

        dispatch_available(&mut queue, &mut probe).unwrap();

        assert_eq!(probe.replies, index + 1);
    }
}

#[stilra_unit::test]
fn a_closed_transport_is_reported_as_an_error() {
    let (server, _connection, mut queue) = client();
    server.shutdown(Shutdown::Both).unwrap();

    assert!(dispatch_available(&mut queue, &mut Probe::default()).is_err());
}
