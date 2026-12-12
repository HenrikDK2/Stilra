use super::*;

mod cursor;
mod properties;

pub use cursor::argb32_format;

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
const OPCODE_GET_WINDOW_ATTRIBUTES: u8 = 3;
const OPCODE_DESTROY_WINDOW: u8 = 4;
const OPCODE_REPARENT_WINDOW: u8 = 7;
const OPCODE_MAP_WINDOW: u8 = 8;
const OPCODE_UNMAP_WINDOW: u8 = 10;
const OPCODE_CONFIGURE_WINDOW: u8 = 12;
const OPCODE_GET_GEOMETRY: u8 = 14;
const OPCODE_QUERY_TREE: u8 = 15;
const OPCODE_GRAB_KEY: u8 = 33;
const OPCODE_GRAB_SERVER: u8 = 36;
const OPCODE_UNGRAB_SERVER: u8 = 37;
const OPCODE_SET_INPUT_FOCUS: u8 = 42;
const OPCODE_GET_INPUT_FOCUS: u8 = 43;
const OPCODE_CLEAR_AREA: u8 = 61;
const OPCODE_KILL_CLIENT: u8 = 113;

/// ChangeWindowAttributes value-mask bits.
const CW_BACK_PIXEL: u32 = 1 << 1;
const CW_OVERRIDE_REDIRECT: u32 = 1 << 9;
const CW_CURSOR: u32 = 1 << 14;
const CW_EVENT_MASK: u32 = 1 << 11;

/// ConfigureWindow value-mask bits: x, y, width, height, border, sibling, stack mode.
const CONFIGURE_MASK_ALL: u16 = 0b111_1111;
const CONFIGURE_MAX_VALUES: usize = 7;

/// CreateWindow fields: InputOutput class, copied depth and visual.
const WINDOW_CLASS_INPUT_OUTPUT: u32 = 1;
const CREATE_WINDOW_SIZE: u32 = 1 | (1 << 16);

/// GrabKey fields: asynchronous pointer and keyboard modes, owner_events false.
const GRAB_MODE_ASYNC: u32 = 1;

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
    pub fn grab_key(&mut self, window: u32, key: u8, modifiers: u16) -> Sequence {
        let modifiers_key_and_pointer_mode =
            u32::from(modifiers) | (u32::from(key) << 16) | (GRAB_MODE_ASYNC << 24);

        self.request(
            OPCODE_GRAB_KEY,
            0,
            &[window, modifiers_key_and_pointer_mode, GRAB_MODE_ASYNC],
            &[],
        )
    }

    pub fn background_pixel(&mut self, window: u32, pixel: u32) -> Sequence {
        self.request(
            OPCODE_CHANGE_WINDOW_ATTRIBUTES,
            0,
            &[window, CW_BACK_PIXEL, pixel],
            &[],
        )
    }

    pub fn clear_window(&mut self, window: u32) -> Sequence {
        self.request(OPCODE_CLEAR_AREA, 0, &[window, 0, 0], &[])
    }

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

    pub fn set_override_redirect(&mut self, window: u32, enabled: bool) -> Sequence {
        self.request(
            OPCODE_CHANGE_WINDOW_ATTRIBUTES,
            0,
            &[window, CW_OVERRIDE_REDIRECT, enabled.into()],
            &[],
        )
    }

    pub fn reparent_window(&mut self, window: u32, parent: u32, x: i16, y: i16) -> Sequence {
        let coordinates = u32::from(x as u16) | (u32::from(y as u16) << 16);

        self.request(
            OPCODE_REPARENT_WINDOW,
            0,
            &[window, parent, coordinates],
            &[],
        )
    }

    pub fn destroy_window(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_DESTROY_WINDOW, 0, &[id], &[])
    }

    pub fn map_window(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_MAP_WINDOW, 0, &[id], &[])
    }

    pub fn unmap_window(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_UNMAP_WINDOW, 0, &[id], &[])
    }

    pub fn get_window_attributes(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_GET_WINDOW_ATTRIBUTES, 0, &[id], &[])
    }

    pub fn get_geometry(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_GET_GEOMETRY, 0, &[id], &[])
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

    pub fn grab_server(&mut self) -> Sequence {
        self.request(OPCODE_GRAB_SERVER, 0, &[], &[])
    }

    pub fn ungrab_server(&mut self) -> Sequence {
        self.request(OPCODE_UNGRAB_SERVER, 0, &[], &[])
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
