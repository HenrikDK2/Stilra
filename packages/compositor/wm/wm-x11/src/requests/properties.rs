use super::*;

/// Core request opcodes for atoms, properties, selections and events.
const OPCODE_INTERN_ATOM: u8 = 16;
const OPCODE_GET_ATOM_NAME: u8 = 17;
const OPCODE_CHANGE_PROPERTY: u8 = 18;
const OPCODE_DELETE_PROPERTY: u8 = 19;
const OPCODE_GET_PROPERTY: u8 = 20;
const OPCODE_SET_SELECTION_OWNER: u8 = 22;
const OPCODE_GET_SELECTION_OWNER: u8 = 23;
const OPCODE_CONVERT_SELECTION: u8 = 24;
const OPCODE_SEND_EVENT: u8 = 25;
const OPCODE_QUERY_EXTENSION: u8 = 98;

/// Extension request numbers, sent in the byte after the extension opcode.
const EXTENSION_QUERY_VERSION: u8 = 0;
const XFIXES_SELECT_SELECTION_INPUT: u8 = 2;
const COMPOSITE_REDIRECT_SUBWINDOWS: u8 = 2;

/// Wire event codes for events built with SendEvent.
const EVENT_CODE_SELECTION_NOTIFY: u8 = 31;
const EVENT_CODE_CLIENT_MESSAGE: u8 = 33;
const CLIENT_MESSAGE_FORMAT_32: u8 = 32;

impl Connection {
    pub fn intern_atom(&mut self, name: &[u8], existing: bool) -> Sequence {
        let name_length = u16::try_from(name.len()).map_err(|_| bad())?;

        self.request(
            OPCODE_INTERN_ATOM,
            existing.into(),
            &[name_length.into()],
            name,
        )
    }

    pub fn get_atom_name(&mut self, id: u32) -> Sequence {
        self.request(OPCODE_GET_ATOM_NAME, 0, &[id], &[])
    }

    /// Reads `range` of a property. `kind` 0 accepts any type. `delete` removes
    /// the property once fully read.
    pub fn get_property(
        &mut self,
        window: u32,
        atom: u32,
        kind: u32,
        range: PropertyRange,
        delete: bool,
    ) -> Sequence {
        self.request(
            OPCODE_GET_PROPERTY,
            delete.into(),
            &[window, atom, kind, range.offset, range.length],
            &[],
        )
    }

    /// Replace property contents. Multibyte data uses little-endian wire order.
    pub fn change_property(
        &mut self,
        window: u32,
        atom: u32,
        kind: u32,
        format: u8,
        data: &[u8],
    ) -> Sequence {
        let bytes_per_unit = format as usize / 8;
        let valid_format = matches!(format, 8 | 16 | 32);

        if !valid_format || !data.len().is_multiple_of(bytes_per_unit) {
            return Err(bad());
        }

        let unit_count = (data.len() / bytes_per_unit) as u32;

        self.request(
            OPCODE_CHANGE_PROPERTY,
            0,
            &[window, atom, kind, format.into(), unit_count],
            data,
        )
    }

    pub fn delete_property(&mut self, window: u32, atom: u32) -> Sequence {
        self.request(OPCODE_DELETE_PROPERTY, 0, &[window, atom], &[])
    }

    pub fn send_event(&mut self, dest: u32, mask: u32, event: &[u8; 32]) -> Sequence {
        self.request(OPCODE_SEND_EVENT, 0, &[dest, mask], event)
    }

    pub fn client_message(
        &mut self,
        dest: u32,
        mask: u32,
        window: u32,
        kind: u32,
        data: [u32; 5],
    ) -> Sequence {
        let mut event = [0; 32];
        event[..2].copy_from_slice(&[EVENT_CODE_CLIENT_MESSAGE, CLIENT_MESSAGE_FORMAT_32]);

        let words = [window, kind].into_iter().chain(data);

        for (slot, value) in event[4..].as_chunks_mut::<4>().0.iter_mut().zip(words) {
            slot.copy_from_slice(&value.to_le_bytes())
        }

        self.send_event(dest, mask, &event)
    }

    pub fn selection_notify(
        &mut self,
        requestor: u32,
        selection: u32,
        target: u32,
        property: u32,
        time: u32,
    ) -> Sequence {
        let mut event = [0; 32];
        event[0] = EVENT_CODE_SELECTION_NOTIFY;

        let words = [time, requestor, selection, target, property];

        for (slot, value) in event[4..24].as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *slot = value.to_le_bytes();
        }

        self.send_event(requestor, 0, &event)
    }

    pub fn get_selection_owner(&mut self, selection: u32) -> Sequence {
        self.request(OPCODE_GET_SELECTION_OWNER, 0, &[selection], &[])
    }

    pub fn set_selection_owner(&mut self, owner: u32, selection: u32, time: u32) -> Sequence {
        self.request(
            OPCODE_SET_SELECTION_OWNER,
            0,
            &[owner, selection, time],
            &[],
        )
    }

    pub fn convert_selection(
        &mut self,
        requestor: u32,
        selection: u32,
        target: u32,
        property: u32,
        time: u32,
    ) -> Sequence {
        self.request(
            OPCODE_CONVERT_SELECTION,
            0,
            &[requestor, selection, target, property, time],
            &[],
        )
    }

    pub fn query_extension(&mut self, name: &[u8]) -> Sequence {
        let name_length = u16::try_from(name.len()).map_err(|_| bad())?;

        self.request(OPCODE_QUERY_EXTENSION, 0, &[name_length.into()], name)
    }

    pub fn extension_version(&mut self, extension: Extension, major: u32, minor: u32) -> Sequence {
        self.request(
            extension.opcode,
            EXTENSION_QUERY_VERSION,
            &[major, minor],
            &[],
        )
    }

    pub fn xfixes_select_selection_input(
        &mut self,
        extension: Extension,
        window: u32,
        selection: u32,
        mask: u32,
    ) -> Sequence {
        let sequence = self.request(
            extension.opcode,
            XFIXES_SELECT_SELECTION_INPUT,
            &[window, selection, mask],
            &[],
        )?;
        self.fixes_event = Some(extension.first_event);

        Ok(sequence)
    }

    pub fn composite_redirect_subwindows(
        &mut self,
        extension: Extension,
        window: u32,
        manual: bool,
    ) -> Sequence {
        self.request(
            extension.opcode,
            COMPOSITE_REDIRECT_SUBWINDOWS,
            &[window, manual.into()],
            &[],
        )
    }
}
