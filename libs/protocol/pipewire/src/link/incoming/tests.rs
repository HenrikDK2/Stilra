use super::*;
use crate::frame::{begin_message, end_message};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use stilra_sys::eventfd::EventFd;

fn frame_bytes(object_id: u32, opcode: u8, seq: u32, payload: &[u8], n_fds: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let start = begin_message(&mut out, object_id, opcode, seq);
    out.extend_from_slice(payload);
    end_message(&mut out, start, n_fds).unwrap();
    out
}

#[test]
fn missing_fds_on_complete_frame_errors_immediately_instead_of_stealing_later_fds() {
    let (client, server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let mut receiver = Receiver::new();

    // Frame 1 claims 1 fd but sends 0 fds.
    let msg1 = frame_bytes(0, 1, 1, &[0u8; 8], 1);
    ancillary::send(server.as_fd(), &msg1, &[]).unwrap();

    assert_eq!(receiver.fill(client.as_fd()).unwrap(), Fill::Data);
    let err = receiver.next_frame().unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn missing_fds_cannot_steal_subsequent_message_fds_even_when_both_filled_before_decode() {
    let (client, server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let mut receiver = Receiver::new();

    // Message 1 claims 1 fd, sends 0 fds.
    let msg1 = frame_bytes(0, 1, 1, &[0u8; 8], 1);
    ancillary::send(server.as_fd(), &msg1, &[]).unwrap();
    assert_eq!(receiver.fill(client.as_fd()).unwrap(), Fill::Data);

    // Message 2 arrives with 1 legitimate fd before next_frame() is called.
    let fd = EventFd::new(0, false).unwrap();
    let msg2 = frame_bytes(0, 2, 2, &[0u8; 8], 1);
    ancillary::send(server.as_fd(), &msg2, &[fd.as_fd()]).unwrap();
    assert_eq!(receiver.fill(client.as_fd()).unwrap(), Fill::Data);

    // Message 1 must NOT steal Message 2's fd!
    let err = receiver.next_frame().unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn split_send_fds_and_batched_messages_deliver_exact_fds_per_frame() {
    let (client, server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let mut receiver = Receiver::new();

    // Split 1 message claiming 2 fds across two sendmsg calls (each carrying bytes + 1 fd).
    let fd1 = EventFd::new(0, false).unwrap();
    let fd2 = EventFd::new(0, false).unwrap();
    let msg = frame_bytes(7, 3, 1, &[1, 2, 3, 4, 5, 6, 7, 8], 2);

    ancillary::send(server.as_fd(), &msg[..8], &[fd1.as_fd()]).unwrap();
    assert_eq!(receiver.fill(client.as_fd()).unwrap(), Fill::Data);
    assert!(receiver.next_frame().unwrap().is_none());

    ancillary::send(server.as_fd(), &msg[8..], &[fd2.as_fd()]).unwrap();
    assert_eq!(receiver.fill(client.as_fd()).unwrap(), Fill::Data);

    let (frame, fds) = receiver.next_frame().unwrap().unwrap();
    assert_eq!(frame.header.object_id, 7);
    assert_eq!(fds.len(), 2);
    let _ = receiver.take_fd(&fds, 0).unwrap();
    let _ = receiver.take_fd(&fds, 1).unwrap();
    assert!(receiver.take_fd(&fds, 2).is_err());
    receiver.compact();

    // Batched send: 2 messages in one sendmsg, 1 fd each.
    let fd3 = EventFd::new(0, false).unwrap();
    let fd4 = EventFd::new(0, false).unwrap();
    let mut batch = frame_bytes(8, 1, 2, &[], 1);
    batch.extend(frame_bytes(9, 2, 3, &[], 1));
    ancillary::send(server.as_fd(), &batch, &[fd3.as_fd(), fd4.as_fd()]).unwrap();
    assert_eq!(receiver.fill(client.as_fd()).unwrap(), Fill::Data);

    let (f1, r1) = receiver.next_frame().unwrap().unwrap();
    assert_eq!(f1.header.object_id, 8);
    let _ = receiver.take_fd(&r1, 0).unwrap();

    let (f2, r2) = receiver.next_frame().unwrap().unwrap();
    assert_eq!(f2.header.object_id, 9);
    let _ = receiver.take_fd(&r2, 0).unwrap();
    assert!(receiver.next_frame().unwrap().is_none());
}
