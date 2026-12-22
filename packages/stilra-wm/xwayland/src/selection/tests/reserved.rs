//! A reader that names a window we listen to ourselves.

use super::*;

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
