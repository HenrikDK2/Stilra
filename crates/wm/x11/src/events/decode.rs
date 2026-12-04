use super::*;

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub(crate) fn decode(b: &[u8], fixes: Option<u8>) -> Packet<'_> {
    let tag = b[0] & 127;
    let w = |i| word(b, i);
    let sequence = short(b, 2);
    let event = w(4);
    let window = w(8);
    Packet::Event(match tag {
        0 => {
            return Packet::Error {
                sequence,
                code: b[1],
                value: event,
                major: b[10],
                minor: short(b, 8),
            };
        }
        1 => return Packet::Reply(Reply { sequence, bytes: b }),
        2 | 3 => Event::Key {
            window: w(12),
            code: b[1],
            pressed: tag == 2,
        },
        4 | 5 => Event::Button {
            window: w(12),
            button: b[1],
            pressed: tag == 4,
        },
        9 | 10 => Event::Focus {
            window: event,
            entered: tag == 9,
        },
        16 => Event::Create {
            parent: event,
            window,
            geometry: geometry(b, 12),
            override_redirect: b[22] != 0,
        },
        17 => Event::Destroy { event, window },
        18 => Event::Unmap {
            event,
            window,
            from_configure: b[12] != 0,
        },
        19 => Event::Map {
            event,
            window,
            override_redirect: b[12] != 0,
        },
        20 => Event::MapRequest {
            parent: event,
            window,
        },
        21 => Event::Reparent {
            event,
            window,
            parent: w(12),
            x: short(b, 16) as i16,
            y: short(b, 18) as i16,
            override_redirect: b[20] != 0,
        },
        22 => Event::Configure {
            synthetic: b[0] & 128 != 0,
            event,
            window,
            sibling: w(12),
            geometry: geometry(b, 16),
            override_redirect: b[26] != 0,
        },
        23 => Event::ConfigureRequest {
            parent: event,
            window,
            sibling: w(12),
            geometry: geometry(b, 16),
            mask: short(b, 26),
            stack_mode: b[1],
        },
        28 => Event::Property {
            window: event,
            atom: window,
            time: w(12),
            deleted: b[16] != 0,
        },
        29 => Event::SelectionClear {
            time: event,
            owner: window,
            selection: w(12),
        },
        30 => Event::SelectionRequest {
            time: event,
            owner: window,
            requestor: w(12),
            selection: w(16),
            target: w(20),
            property: w(24),
        },
        31 => Event::SelectionNotify {
            time: event,
            requestor: window,
            selection: w(12),
            target: w(16),
            property: w(20),
        },
        33 => Event::ClientMessage {
            window: event,
            kind: window,
            format: b[1],
            data: std::array::from_fn(|i| w(12 + 4 * i)),
        },
        n if Some(n) == fixes => Event::SelectionOwner {
            subtype: b[1],
            window: event,
            owner: window,
            selection: w(12),
            time: w(16),
            selection_time: w(20),
        },
        n => Event::Unknown(n),
    })
}
