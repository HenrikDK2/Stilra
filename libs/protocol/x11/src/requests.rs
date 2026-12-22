use super::*;

mod cursor;
mod properties;
mod randr;

pub use cursor::argb32_format;
pub use randr::{randr_output_name, randr_outputs};

pub type Sequence = io::Result<u16>;

/// Event mask bits for SelectInput.
const EVENT_MASK_PROPERTY_CHANGE: u32 = 1 << 22;
const EVENT_MASK_SUBSTRUCTURE_NOTIFY: u32 = 1 << 19;
const EVENT_MASK_SUBSTRUCTURE_REDIRECT: u32 = 1 << 20;

/// Events a window manager selects on the root window.
pub const ROOT_EVENTS: u32 =
    EVENT_MASK_SUBSTRUCTURE_NOTIFY | EVENT_MASK_SUBSTRUCTURE_REDIRECT | EVENT_MASK_PROPERTY_CHANGE;

/// Core window request opcodes.
const OPCODE_CREATE_WINDOW: u8 = 1;
const OPCODE_CHANGE_WINDOW_ATTRIBUTES: u8 = 2;
const OPCODE_DESTROY_WINDOW: u8 = 4;
const OPCODE_MAP_WINDOW: u8 = 8;
const OPCODE_CONFIGURE_WINDOW: u8 = 12;
const OPCODE_QUERY_TREE: u8 = 15;
const OPCODE_SET_INPUT_FOCUS: u8 = 42;
const OPCODE_GET_INPUT_FOCUS: u8 = 43;
const OPCODE_KILL_CLIENT: u8 = 113;

const CW_CURSOR: u32 = 1 << 14;
const CW_EVENT_MASK: u32 = 1 << 11;

/// ConfigureWindow value-mask bits: x, y, width, height, border, sibling, stack mode.
const CONFIGURE_MASK_ALL: u16 = 0b111_1111;
const CONFIGURE_MAX_VALUES: usize = 7;

/// CreateWindow fields: InputOutput class, copied depth and visual.
const WINDOW_CLASS_INPUT_OUTPUT: u32 = 1;
const CREATE_WINDOW_SIZE: u32 = 1 | (1 << 16);

/// SetInputFocus revert_to values.
const REVERT_TO_NONE: u8 = 0;
const REVERT_TO_POINTER_ROOT: u8 = 2;

/// Optional-extension identifiers returned by QueryExtension.
#[derive(Debug, Clone, Copy)]
pub struct Extension {
    pub opcode: u8,
    pub first_event: u8,
    pub first_error: u8,
}

/// Window of a property read: start offset and length, both in 32-bit words.
#[derive(Debug, Clone, Copy)]
pub struct PropertyRange {
    pub offset: u32,
    pub length: u32,
}

impl PropertyRange {
    pub const fn new(offset: u32, length: u32) -> Self {
        Self { offset, length }
    }
}

impl Connection {
    pub fn select_input(&mut self, window: u32, mask: u32) -> Sequence {
        self.request(
            OPCODE_CHANGE_WINDOW_ATTRIBUTES,
            0,
            &[window, CW_EVENT_MASK, mask],
            &[],
        )
    }

    pub fn configure_window(&mut self, window: u32, mask: u16, values: &[u32]) -> Sequence {
        if mask & !CONFIGURE_MASK_ALL != 0 || mask.count_ones() as usize != values.len() {
            return Err(bad());
        }

        let mut args = [0; 2 + CONFIGURE_MAX_VALUES];
        args[0] = window;
        args[1] = mask.into();
        args[2..2 + values.len()].copy_from_slice(values);

        self.request(OPCODE_CONFIGURE_WINDOW, 0, &args[..2 + values.len()], &[])
    }

    pub fn create_window(&mut self, id: u32, parent: u32) -> Sequence {
        let position = 0;
        let border_and_class = WINDOW_CLASS_INPUT_OUTPUT << 16;
        let visual_copied_from_parent = 0;
        let no_attributes = 0;

        self.request(
            OPCODE_CREATE_WINDOW,
            0,
            &[
                id,
                parent,
                position,
                CREATE_WINDOW_SIZE,
                border_and_class,
                visual_copied_from_parent,
                no_attributes,
            ],
            &[],
        )
    }

    pub fn destroy_window(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_DESTROY_WINDOW, 0, &[id], &[])
    }

    pub fn map_window(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_MAP_WINDOW, 0, &[id], &[])
    }

    pub fn query_tree(&mut self, window: u32) -> Sequence {
        self.request(OPCODE_QUERY_TREE, 0, &[window], &[])
    }

    /// The special focus target None is zero, not PointerRoot (one).
    pub fn set_input_focus(&mut self, window: u32, time: u32) -> Sequence {
        let revert = if window == 0 {
            REVERT_TO_NONE
        } else {
            REVERT_TO_POINTER_ROOT
        };

        self.request(OPCODE_SET_INPUT_FOCUS, revert, &[window, time], &[])
    }

    pub fn get_input_focus(&mut self) -> Sequence {
        self.request(OPCODE_GET_INPUT_FOCUS, 0, &[], &[])
    }

    pub fn kill_client(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_KILL_CLIENT, 0, &[id], &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfocus_encodes_none_and_preserves_x_timestamp() {
        let (socket, _peer) = UnixStream::pair().unwrap();
        let mut connection = Connection::new(socket, None).unwrap();
        connection.setup = Some(Setup {
            resource_base: 0,
            resource_mask: 0,
            max_request_words: 3,
            screens: Vec::new(),
        });
        connection.tx.clear();

        connection.set_input_focus(0, 0x1234_5678).unwrap();
        assert_eq!(
            connection.tx,
            [42, 0, 3, 0, 0, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]
        );
    }
}
