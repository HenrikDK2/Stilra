use super::*;

/// Event, reply and error codes from the first byte of a packet.
const CODE_ERROR: u8 = 0;
const CODE_KEY_PRESS: u8 = 2;
const CODE_KEY_RELEASE: u8 = 3;
const CODE_BUTTON_PRESS: u8 = 4;
const CODE_BUTTON_RELEASE: u8 = 5;
const CODE_MOTION_NOTIFY: u8 = 6;
const CODE_FOCUS_IN: u8 = 9;
const CODE_FOCUS_OUT: u8 = 10;
const CODE_CREATE_NOTIFY: u8 = 16;
const CODE_DESTROY_NOTIFY: u8 = 17;
const CODE_UNMAP_NOTIFY: u8 = 18;
const CODE_MAP_NOTIFY: u8 = 19;
const CODE_MAP_REQUEST: u8 = 20;
const CODE_REPARENT_NOTIFY: u8 = 21;
const CODE_CONFIGURE_NOTIFY: u8 = 22;
const CODE_CONFIGURE_REQUEST: u8 = 23;
const CODE_PROPERTY_NOTIFY: u8 = 28;
const CODE_SELECTION_CLEAR: u8 = 29;
const CODE_SELECTION_REQUEST: u8 = 30;
const CODE_SELECTION_NOTIFY: u8 = 31;
const CODE_CLIENT_MESSAGE: u8 = 33;

/// Set in byte 0 when the event came from a SendEvent request.
const SEND_EVENT_FLAG: u8 = 128;

/// Byte offsets shared by most events.
const OFFSET_SEQUENCE: usize = 2;
const OFFSET_FIRST_WINDOW: usize = 4;
const OFFSET_SECOND_WINDOW: usize = 8;

/// Number of 32-bit words in a ClientMessage payload.
const CLIENT_MESSAGE_WORDS: usize = 5;

/// Decodes one complete 32-byte packet (or a longer reply).
/// `fixes_event` is the first event code of the XFixes extension, if enabled.
pub(crate) fn decode(bytes: &[u8], fixes_event: Option<u8>) -> Packet<'_> {
    let code = bytes[0] & !SEND_EVENT_FLAG;
    let sequence = short(bytes, OFFSET_SEQUENCE);

    match code {
        CODE_ERROR => Packet::Error {
            sequence,
            code: bytes[1],
            value: word(bytes, OFFSET_FIRST_WINDOW),
            major: bytes[10],
            minor: short(bytes, 8),
        },
        CODE_REPLY => Packet::Reply(Reply { sequence, bytes }),
        _ => Packet::Event(decode_event(code, bytes, fixes_event)),
    }
}

fn decode_event(code: u8, bytes: &[u8], fixes_event: Option<u8>) -> Event {
    let word_at = |offset| word(bytes, offset);

    match code {
        CODE_KEY_PRESS | CODE_KEY_RELEASE => Event::Key {
            window: word_at(12),
            code: bytes[1],
            pressed: code == CODE_KEY_PRESS,
        },
        CODE_BUTTON_PRESS | CODE_BUTTON_RELEASE => Event::Button {
            window: word_at(12),
            button: bytes[1],
            pressed: code == CODE_BUTTON_PRESS,
            x: short(bytes, 24) as i16,
            y: short(bytes, 26) as i16,
        },
        CODE_MOTION_NOTIFY => Event::Motion {
            window: word_at(12),
            root_x: short(bytes, 20) as i16,
            root_y: short(bytes, 22) as i16,
        },
        CODE_FOCUS_IN | CODE_FOCUS_OUT => Event::Focus {
            window: word_at(OFFSET_FIRST_WINDOW),
            entered: code == CODE_FOCUS_IN,
        },
        CODE_CREATE_NOTIFY..=CODE_CONFIGURE_REQUEST => decode_structure_event(code, bytes),
        _ => decode_property_event(code, bytes, fixes_event),
    }
}

/// Window create, destroy, map, unmap, reparent and configure events.
/// Word at 4 is the window the event was selected on ("event window"),
/// word at 8 is the window the event is about.
fn decode_structure_event(code: u8, bytes: &[u8]) -> Event {
    let word_at = |offset| word(bytes, offset);
    let event_window = word_at(OFFSET_FIRST_WINDOW);
    let subject_window = word_at(OFFSET_SECOND_WINDOW);

    match code {
        CODE_CREATE_NOTIFY => Event::Create {
            parent: event_window,
            window: subject_window,
            geometry: geometry(bytes, 12),
            override_redirect: bytes[22] != 0,
        },
        CODE_DESTROY_NOTIFY => Event::Destroy {
            event: event_window,
            window: subject_window,
        },
        CODE_UNMAP_NOTIFY => Event::Unmap {
            event: event_window,
            window: subject_window,
            from_configure: bytes[12] != 0,
        },
        CODE_MAP_NOTIFY => Event::Map {
            event: event_window,
            window: subject_window,
            override_redirect: bytes[12] != 0,
        },
        CODE_MAP_REQUEST => Event::MapRequest {
            parent: event_window,
            window: subject_window,
        },
        CODE_REPARENT_NOTIFY => Event::Reparent {
            event: event_window,
            window: subject_window,
            parent: word_at(12),
            x: short(bytes, 16) as i16,
            y: short(bytes, 18) as i16,
            override_redirect: bytes[20] != 0,
        },
        CODE_CONFIGURE_NOTIFY => Event::Configure {
            synthetic: bytes[0] & SEND_EVENT_FLAG != 0,
            event: event_window,
            window: subject_window,
            sibling: word_at(12),
            geometry: geometry(bytes, 16),
            override_redirect: bytes[26] != 0,
        },
        _ => Event::ConfigureRequest {
            parent: event_window,
            window: subject_window,
            sibling: word_at(12),
            geometry: geometry(bytes, 16),
            mask: short(bytes, 26),
            stack_mode: bytes[1],
        },
    }
}

/// Property, selection, client message and XFixes selection events.
fn decode_property_event(code: u8, bytes: &[u8], fixes_event: Option<u8>) -> Event {
    let word_at = |offset| word(bytes, offset);
    let first_word = word_at(OFFSET_FIRST_WINDOW);
    let second_word = word_at(OFFSET_SECOND_WINDOW);

    match code {
        CODE_PROPERTY_NOTIFY => Event::Property {
            window: first_word,
            atom: second_word,
            time: word_at(12),
            deleted: bytes[16] != 0,
        },
        CODE_SELECTION_CLEAR => Event::SelectionClear {
            time: first_word,
            owner: second_word,
            selection: word_at(12),
        },
        CODE_SELECTION_REQUEST => Event::SelectionRequest {
            time: first_word,
            owner: second_word,
            requestor: word_at(12),
            selection: word_at(16),
            target: word_at(20),
            property: word_at(24),
        },
        CODE_SELECTION_NOTIFY => Event::SelectionNotify {
            time: first_word,
            requestor: second_word,
            selection: word_at(12),
            target: word_at(16),
            property: word_at(20),
        },
        CODE_CLIENT_MESSAGE => Event::ClientMessage {
            window: first_word,
            kind: second_word,
            format: bytes[1],
            data: std::array::from_fn::<_, CLIENT_MESSAGE_WORDS, _>(|index| {
                word_at(12 + 4 * index)
            }),
        },
        code if Some(code) == fixes_event => Event::SelectionOwner {
            subtype: bytes[1],
            window: first_word,
            owner: second_word,
            selection: word_at(12),
            time: word_at(16),
            selection_time: word_at(20),
        },
        code => Event::Unknown(code),
    }
}
