use super::*;
use std::{
    fs::File,
    io::{Read, Write},
    os::fd::OwnedFd,
    sync::Arc,
};

const TOKEN: u64 = FIRST + 1;

fn connection() -> (Connection, UnixStream) {
    let (socket, peer) = UnixStream::pair().unwrap();
    (Connection::new(socket, None).unwrap(), peer)
}

pub(super) fn ready_connection() -> (Connection, UnixStream) {
    let (mut conn, mut peer) = connection();
    peer.set_nonblocking(true).unwrap();
    conn.flush().unwrap();
    peer.read_exact(&mut [0; 12]).unwrap();
    let mut setup = [0; 80];
    setup[0] = 1;
    setup[2..4].copy_from_slice(&11_u16.to_le_bytes());
    setup[6..8].copy_from_slice(&18_u16.to_le_bytes());
    setup[26..28].copy_from_slice(&u16::MAX.to_le_bytes());
    setup[28] = 1;
    setup[40..44].copy_from_slice(&1_u32.to_le_bytes());
    peer.write_all(&setup).unwrap();
    conn.read().unwrap();
    assert!(matches!(
        conn.next_packet().unwrap(),
        Some(stilra_x11::Packet::Ready)
    ));

    (conn, peer)
}

fn watched_receive(selection: &mut Selection, poll: &Poll) -> (UnixStream, UnixStream) {
    let (socket, writer) = UnixStream::pair().unwrap();
    socket.set_nonblocking(true).unwrap();
    let duplicate = socket.try_clone().unwrap();
    poll.watch(socket.as_fd(), TOKEN).unwrap();
    selection.transfers.insert(
        TOKEN,
        (
            0,
            Transfer::Receive {
                socket,
                request: Event::SelectionRequest {
                    owner: 10,
                    requestor: 20,
                    selection: 30,
                    target: 40,
                    property: 50,
                    time: 60,
                },
                bytes: Vec::new(),
            },
        ),
    );

    (writer, duplicate)
}

fn assert_notify(bytes: &[u8], property: u32) {
    assert_eq!(&bytes[..4], &[25, 0, 11, 0]);
    assert_eq!(&bytes[4..8], &20_u32.to_le_bytes());
    assert_eq!(bytes[12], 31);
    for (field, value) in bytes[16..36]
        .as_chunks::<4>()
        .0
        .iter()
        .zip([60, 20, 30, 40, property])
    {
        assert_eq!(field, &value.to_le_bytes());
    }
}

fn watched_send(selection: &mut Selection, poll: &Poll) -> (UnixStream, File) {
    let (socket, receiver) = UnixStream::pair().unwrap();
    let duplicate = File::from(OwnedFd::from(socket.try_clone().unwrap()));
    let file = File::from(OwnedFd::from(socket));
    poll.watch(file.as_fd(), TOKEN).unwrap();
    poll.interest(file.as_fd(), TOKEN, false, true).unwrap();
    selection.transfers.insert(
        TOKEN,
        (
            0,
            Transfer::Send {
                file,
                text: Arc::from(&b"text"[..]),
                offset: 0,
            },
        ),
    );

    (receiver, duplicate)
}

#[test]
fn completed_send_unregisters_a_shared_destination() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (mut receiver, _duplicate) = watched_send(&mut selection, &poll);
    let (mut conn, _peer) = connection();
    selection
        .service(&mut conn, &poll, TOKEN, false, false)
        .unwrap();
    let mut bytes = [0; 4];
    receiver.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"text");
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn failed_send_unregisters_a_shared_destination() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (receiver, _duplicate) = watched_send(&mut selection, &poll);
    drop(receiver);
    let (mut conn, _peer) = connection();
    selection
        .service(&mut conn, &poll, TOKEN, false, false)
        .unwrap();
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn expired_send_unregisters_a_shared_destination() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (_receiver, _duplicate) = watched_send(&mut selection, &poll);
    let (mut conn, _peer) = connection();
    selection.expire(&mut conn, &poll, DEADLINE_NS).unwrap();
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn reset_unregisters_a_shared_destination() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (_receiver, _duplicate) = watched_send(&mut selection, &poll);
    selection.clear(&poll);
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn completed_receive_keeps_partial_data_and_unregisters_its_socket() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (mut writer, _duplicate) = watched_receive(&mut selection, &poll);
    let (mut conn, mut peer) = ready_connection();
    writer.write_all(b"part").unwrap();
    selection
        .service(&mut conn, &poll, TOKEN, true, false)
        .unwrap();
    assert_eq!(selection.count(true), 1);
    writer.write_all(b"more").unwrap();
    drop(writer);
    selection
        .service(&mut conn, &poll, TOKEN, true, false)
        .unwrap();
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
    conn.flush().unwrap();
    let mut bytes = [0; 76];
    peer.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes[..4], &[18, 0, 8, 0]);
    assert_eq!(&bytes[24..32], b"partmore");
    assert_notify(&bytes[32..], 50);
}

#[test]
fn x_connection_error_unregisters_the_receive_socket() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (writer, _duplicate) = watched_receive(&mut selection, &poll);
    let (mut conn, _peer) = connection();
    drop(writer);
    assert!(
        selection
            .service(&mut conn, &poll, TOKEN, true, false)
            .is_err()
    );
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn receive_transfer_refuses_without_property_write_when_disallowed_or_locked() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (mut writer, _duplicate) = watched_receive(&mut selection, &poll);
    let (mut conn, mut peer) = ready_connection();
    writer.write_all(b"secret").unwrap();
    drop(writer);
    // Focus left X11 or session locked before transfer completed: must refuse
    // with property=0 and never write clipboard bytes to the X11 property.
    selection
        .service(&mut conn, &poll, TOKEN, false, false)
        .unwrap();
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
    conn.flush().unwrap();
    let mut bytes = [0; 44];
    peer.read_exact(&mut bytes).unwrap();
    assert_notify(&bytes, 0);
    assert_eq!(
        peer.read(&mut bytes).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}

#[test]
fn prune_disallowed_cancels_receives_on_focus_loss_and_all_transfers_on_lock() {
    let poll = Poll::new().unwrap();
    let (mut conn, mut peer) = ready_connection();
    let mut selection = Selection::default();
    let (_writer, _dup_r) = watched_receive(&mut selection, &poll);
    let (socket, _receiver) = UnixStream::pair().unwrap();
    let file = File::from(OwnedFd::from(socket));
    let send_token = TOKEN + 1;
    poll.watch(file.as_fd(), send_token).unwrap();
    selection.transfers.insert(
        send_token,
        (
            0,
            Transfer::Send {
                file,
                text: Arc::from(&b"x"[..]),
                offset: 0,
            },
        ),
    );

    // Focus moved to Wayland (unlocked): Receive is refused, Send stays alive.
    selection
        .prune_disallowed(&mut conn, &poll, false, false)
        .unwrap();
    assert_eq!(selection.count(true), 0);
    assert_eq!(selection.count(false), 1);
    conn.flush().unwrap();
    let mut bytes = [0; 44];
    peer.read_exact(&mut bytes).unwrap();
    assert_notify(&bytes, 0);

    // Session locked: remaining Send transfer is also cancelled and unwatched.
    selection
        .prune_disallowed(&mut conn, &poll, false, true)
        .unwrap();
    assert!(selection.transfers.is_empty());
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[test]
fn expiry_refuses_the_original_request_once_and_unregisters_its_socket() {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (mut writer, _duplicate) = watched_receive(&mut selection, &poll);
    let (mut conn, mut peer) = ready_connection();
    selection.expire(&mut conn, &poll, DEADLINE_NS).unwrap();
    selection.expire(&mut conn, &poll, DEADLINE_NS + 1).unwrap();
    assert!(selection.transfers.is_empty());
    writer.write_all(b"late text").unwrap();
    assert_eq!(poll.try_wait().unwrap(), None);
    conn.flush().unwrap();
    let mut bytes = [0; 44];
    peer.read_exact(&mut bytes).unwrap();
    assert_notify(&bytes, 0);
    assert_eq!(
        peer.read(&mut bytes).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}

fn send(started: u64) -> (u64, Transfer) {
    let file = File::open("/dev/null").unwrap();
    let text: Arc<[u8]> = Arc::from(&b"x"[..]);

    (
        started,
        Transfer::Send {
            file,
            text,
            offset: 0,
        },
    )
}

#[test]
fn stuck_transfers_expire_and_are_counted_per_direction() {
    let poll = Poll::new().unwrap();
    let (mut conn, _peer) = connection();
    let mut selection = Selection::default();
    selection.transfers.insert(1, send(0));
    selection.transfers.insert(2, send(DEADLINE_NS));

    assert_eq!(selection.count(false), 2);
    assert_eq!(selection.count(true), 0);

    selection.expire(&mut conn, &poll, DEADLINE_NS + 1).unwrap();
    assert_eq!(selection.transfers.len(), 1);
}

/// The input selections and the notified property after a long text for `requestor`.
fn long_text(requestor: u32) -> (usize, Option<u32>) {
    let poll = Poll::new().unwrap();
    let mut selection = Selection::default();
    let (writer, _duplicate) = watched_receive(&mut selection, &poll);
    let Some((
        _,
        Transfer::Receive {
            request: Event::SelectionRequest {
                requestor: place, ..
            },
            bytes,
            ..
        },
    )) = selection.transfers.get_mut(&TOKEN)
    else {
        unreachable!()
    };
    *place = requestor;
    *bytes = vec![b'x'; LIMIT + 1];
    drop(writer);
    let (mut conn, mut peer) = ready_connection();
    selection
        .service(&mut conn, &poll, TOKEN, true, false)
        .unwrap();
    conn.flush().unwrap();
    let mut sent = Vec::new();
    let _ = peer.read_to_end(&mut sent);

    let (mut masks, mut notified) = (0, None);
    let mut rest = sent.as_slice();
    while !rest.is_empty() {
        let length = usize::from(u16::from_le_bytes([rest[2], rest[3]])) * 4;
        masks += usize::from(rest[0] == 2);
        if rest[0] == 25 {
            notified = Some(u32::from_le_bytes(rest[32..36].try_into().unwrap()));
        }
        rest = &rest[length..];
    }

    (masks, notified)
}

#[test]
fn a_long_text_never_changes_what_we_hear_from_the_root_or_our_own_window() {
    assert_eq!(long_text(20), (1, Some(50)), "a client's window");
    // The setup of `ready_connection`: root 1, and ids from 0 with an empty mask.
    assert_eq!(long_text(1), (0, Some(0)), "the root");
    assert_eq!(long_text(0), (0, Some(0)), "our own window");
}
