use super::*;
use wayland_client::Proxy;

struct Local {
    exchange: Exchange,
    writer: Option<OwnedFd>,
}

impl Dispatch<wl_callback::WlCallback, ()> for Local {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state
            .exchange
            .send(state.writer.take().unwrap(), &vec![b'a'; 256 * 1024])
            .unwrap();
    }
}

#[test]
fn same_process_source_progresses_after_receiver_starts() {
    let (client, mut server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let mut queue = conn.new_event_queue::<Local>();
    let callback = conn.display().sync(&queue.handle(), ());
    let mut exchange = Exchange::new().unwrap();
    let writer = exchange
        .receive(Target::Control("primary", "binary".into()))
        .unwrap();
    let mut state = Local {
        exchange,
        writer: Some(writer),
    };
    for word in [callback.id().protocol_id(), 12 << 16, 1] {
        server.write_all(&word.to_ne_bytes()).unwrap();
    }

    drive(&mut queue, &mut state, |s| &mut s.exchange, |_| true).unwrap();
    assert!(state.writer.is_none());
    assert_eq!(state.exchange.readers, 0);
}

#[test]
fn malformed_paste_is_removed_and_the_next_transfer_can_finish() {
    let mut exchange = Exchange::new().unwrap();
    let writer = exchange.receive(Target::Primary).unwrap();
    std::fs::File::from(writer).write_all(&[0xff]).unwrap();
    assert_eq!(
        exchange.drain().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(exchange.readers, 0);
    drop(exchange.receive(Target::Clipboard).unwrap());
    exchange.drain().unwrap();
    assert_eq!(exchange.readers, 0);
    assert_eq!(
        Target::Primary.finish(Ok(b"p".to_vec())).unwrap(),
        "pasted primary p"
    );
    assert_eq!(
        Target::Clipboard.finish(Ok(b"c".to_vec())).unwrap(),
        "pasted c"
    );
}
