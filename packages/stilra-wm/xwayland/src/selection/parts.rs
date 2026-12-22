//! Text too long for one X11 property travels in parts (ICCCM `INCR`): the owner writes the
//! next part each time the reader deletes the last one, and an empty part ends the text.
use std::io;
use stilra_x11::Connection;

use super::{DEADLINE_NS, LIMIT, MAX_TEXT};

/// Text an X11 client reads from us.
pub(super) struct Outgoing {
    requestor: u32,
    property: u32,
    target: u32,
    text: Vec<u8>,
    offset: usize,
    moved_ns: u64,
}

/// Whether we listen to `window` for ourselves: a root, or a window we made. Selecting
/// input for a reader there would replace the mask that manages X11 windows.
pub(super) fn reserved(conn: &Connection, window: u32) -> bool {
    conn.setup().is_none_or(|setup| {
        window & !setup.resource_mask == setup.resource_base
            || setup.screens.iter().any(|screen| screen.root == window)
    })
}

#[derive(Default)]
pub struct Parts {
    outgoing: Vec<Outgoing>,
    /// What the X11 owner sent so far.
    incoming: Option<Vec<u8>>,
}

impl Parts {
    /// Announces `text` in `property`; its parts follow as the requestor reads them.
    pub(super) fn send(
        &mut self,
        conn: &mut Connection,
        incr: u32,
        (requestor, property, target): (u32, u32, u32),
        text: Vec<u8>,
        now: u64,
    ) -> io::Result<()> {
        // The requestor deletes each part, which only a property watch reports.
        conn.select_input(requestor, crate::WINDOW_EVENTS)?;
        conn.change_property(
            requestor,
            property,
            incr,
            32,
            &(text.len() as u32).to_le_bytes(),
        )?;
        self.outgoing
            .retain(|old| (old.requestor, old.property) != (requestor, property));
        self.outgoing.push(Outgoing {
            requestor,
            property,
            target,
            text,
            offset: 0,
            moved_ns: now,
        });

        Ok(())
    }

    /// `window` deleted `property`: it read the last part.
    pub fn deleted(
        &mut self,
        conn: &mut Connection,
        window: u32,
        property: u32,
        now: u64,
    ) -> io::Result<()> {
        let Some(index) = self
            .outgoing
            .iter()
            .position(|out| (out.requestor, out.property) == (window, property))
        else {
            return Ok(());
        };
        let out = &mut self.outgoing[index];
        let end = out.text.len().min(out.offset + LIMIT);
        let part = &out.text[out.offset..end];
        conn.change_property(window, property, out.target, 8, part)?;

        if part.is_empty() {
            self.outgoing.swap_remove(index);
        } else {
            out.offset = end;
            out.moved_ns = now;
        }

        Ok(())
    }

    pub(super) fn sending(&self) -> usize {
        self.outgoing.len()
    }

    pub(super) fn expire(&mut self, now: u64) {
        self.outgoing
            .retain(|out| now.saturating_sub(out.moved_ns) < DEADLINE_NS);
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The X11 owner announced parts.
    pub fn expect(&mut self) {
        self.incoming = Some(Vec::new());
    }

    /// The selection has a new owner or none.
    pub fn abandon(&mut self) {
        self.incoming = None;
    }

    pub fn expecting(&self) -> bool {
        self.incoming.is_some()
    }

    /// Takes the next part; returns the whole text after the empty last one.
    pub fn receive(&mut self, part: &[u8]) -> Option<Vec<u8>> {
        if part.is_empty() {
            return self.incoming.take();
        }

        let text = self.incoming.as_mut()?;

        if text.len() + part.len() > MAX_TEXT {
            stilra_log::warn!("app", "X11 clipboard text over {MAX_TEXT} bytes ignored");
            self.incoming = None;
        } else {
            text.extend_from_slice(part);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::ready_connection, *};
    use std::io::Read;

    const PLACE: (u32, u32, u32) = (20, 50, 40);

    /// Opcode and length in bytes of each request made since the last call.
    fn sent(conn: &mut Connection, peer: &mut impl Read) -> Vec<(u8, usize)> {
        conn.flush().unwrap();
        let mut bytes = Vec::new();
        let _ = peer.read_to_end(&mut bytes);
        let mut requests = Vec::new();
        let mut rest = bytes.as_slice();
        while !rest.is_empty() {
            let length = usize::from(u16::from_le_bytes([rest[2], rest[3]])) * 4;
            requests.push((rest[0], length));
            rest = &rest[length..];
        }
        requests
    }

    #[test]
    fn a_long_text_goes_on_with_each_deletion_and_ends_with_an_empty_part() {
        let (mut conn, mut peer) = ready_connection();
        let mut parts = Parts::default();
        parts.send(&mut conn, 9, PLACE, vec![7; 100], 0).unwrap();
        // The property watch, then the announcement with the length.
        assert_eq!(sent(&mut conn, &mut peer), [(2, 16), (18, 28)]);

        parts.deleted(&mut conn, 21, 50, 1).unwrap();
        parts.deleted(&mut conn, 20, 51, 1).unwrap();
        assert_eq!(sent(&mut conn, &mut peer), [], "another window or property");

        parts.deleted(&mut conn, 20, 50, DEADLINE_NS - 1).unwrap();
        assert_eq!(sent(&mut conn, &mut peer), [(18, 124)]);
        parts.expire(DEADLINE_NS);
        assert_eq!(parts.sending(), 1, "each part starts the wait again");
        parts.deleted(&mut conn, 20, 50, DEADLINE_NS).unwrap();
        assert_eq!(sent(&mut conn, &mut peer), [(18, 24)]);
        assert_eq!(parts.sending(), 0);
    }

    #[test]
    fn a_requestor_that_stops_reading_and_a_lock_end_the_text() {
        let (mut conn, _peer) = ready_connection();
        let mut parts = Parts::default();
        for _ in 0..2 {
            parts.send(&mut conn, 9, PLACE, vec![7; 100], 0).unwrap();
        }
        assert_eq!(parts.sending(), 1, "a second request replaces the first");
        parts.expire(DEADLINE_NS);
        assert_eq!(parts.sending(), 0);

        parts.send(&mut conn, 9, PLACE, vec![7; 100], 0).unwrap();
        parts.expect();
        parts.clear();
        assert_eq!(parts.sending(), 0);
        assert!(!parts.expecting());
    }

    #[test]
    fn received_parts_join_until_the_empty_one_and_stay_bounded() {
        let mut parts = Parts::default();
        assert_eq!(parts.receive(b"stray"), None);
        assert_eq!(parts.receive(b""), None);

        parts.expect();
        assert_eq!(parts.receive(b"one "), None);
        assert_eq!(parts.receive(b"two"), None);
        assert_eq!(parts.receive(b"").as_deref(), Some(&b"one two"[..]));
        assert!(!parts.expecting());

        parts.expect();
        assert_eq!(parts.receive(&vec![0; MAX_TEXT]), None);
        assert!(parts.expecting());
        assert_eq!(parts.receive(b"x"), None);
        assert!(!parts.expecting(), "an endless owner is given up");
    }
}
