use super::*;

/// Words read per property request; longer values arrive in several replies.
const METADATA_READ_WORDS: u32 = 16384;

/// `_NET_WM_STATE` client message actions in `data[0]`.
const STATE_ACTION_REMOVE: u32 = 0;
const STATE_ACTION_ADD: u32 = 1;
const STATE_ACTION_TOGGLE: u32 = 2;
const NORMAL_STATE: u32 = 1;
const ICONIC_STATE: u32 = 3;

/// ClientMessage format used by all window manager messages here.
const MESSAGE_FORMAT_WORDS: u8 = FORMAT_WORDS;

impl Atoms {
    /// Select root redirection first and check for Access. Verify ownership with
    /// the returned GetSelectionOwner sequence before announcing MANAGER.
    pub fn acquire(&self, connection: &mut Connection, owner: u32, time: u32) -> Sequence {
        connection.set_selection_owner(owner, self.wm_selection, time)?;

        connection.get_selection_owner(self.wm_selection)
    }

    pub fn announce(
        &self,
        connection: &mut Connection,
        root: u32,
        owner: u32,
        time: u32,
    ) -> Sequence {
        connection.client_message(
            root,
            EVENT_MASK_STRUCTURE_NOTIFY,
            root,
            self.manager,
            [time, self.wm_selection, owner, 0, 0],
        )
    }

    /// Publishes `_NET_SUPPORTING_WM_CHECK` on root and owner, the window
    /// manager name on owner and `_NET_SUPPORTED` on root.
    pub fn publish(
        &self,
        connection: &mut Connection,
        root: u32,
        owner: u32,
        name: &str,
        supported: &[u32],
    ) -> Sequence {
        for window in [root, owner] {
            connection.change_property(
                window,
                self.check,
                ATOM_WINDOW,
                FORMAT_WORDS,
                &owner.to_le_bytes(),
            )?;
        }

        connection.change_property(
            owner,
            self.net_name,
            self.utf8,
            FORMAT_BYTES,
            name.as_bytes(),
        )?;

        let supported_bytes: Vec<u8> = supported
            .iter()
            .flat_map(|atom| atom.to_le_bytes())
            .collect();

        connection.change_property(
            root,
            self.supported,
            ATOM_ATOM,
            FORMAT_WORDS,
            &supported_bytes,
        )
    }

    pub fn set_active(&self, connection: &mut Connection, root: u32, window: u32) -> Sequence {
        connection.change_property(
            root,
            self.active,
            ATOM_WINDOW,
            FORMAT_WORDS,
            &window.to_le_bytes(),
        )
    }

    /// Supply the current state list and reusable scratch space to preserve other states.
    pub fn set_window_states(
        &self,
        connection: &mut Connection,
        window: u32,
        current_states: &[u32],
        scratch: &mut Vec<u8>,
    ) -> Sequence {
        scratch.clear();

        scratch.extend(current_states.iter().flat_map(|state| state.to_le_bytes()));

        connection.change_property(window, self.state, ATOM_ATOM, FORMAT_WORDS, scratch)
    }

    /// Returns the window and requested value of one `_NET_WM_STATE` atom.
    pub fn state_request(
        &self,
        event: Event,
        atom: u32,
        currently_enabled: bool,
    ) -> Option<(u32, bool)> {
        let Event::ClientMessage {
            window,
            kind,
            format: MESSAGE_FORMAT_WORDS,
            data,
        } = event
        else {
            return None;
        };

        // data[1] and data[2] are the one or two states the message changes.
        if kind != self.state || !data[1..3].contains(&atom) {
            return None;
        }

        let enabled = match data[0] {
            STATE_ACTION_REMOVE => false,
            STATE_ACTION_ADD => true,
            STATE_ACTION_TOGGLE => !currently_enabled,
            _ => return None,
        };

        Some((window, enabled))
    }

    /// Publish ICCCM NormalState or IconicState with no icon window.
    pub fn set_iconic(&self, connection: &mut Connection, window: u32, iconic: bool) -> Sequence {
        let state = if iconic { ICONIC_STATE } else { NORMAL_STATE };
        let mut data = [0; 8];
        data[..4].copy_from_slice(&state.to_le_bytes());

        connection.change_property(window, self.wm_state, self.wm_state, FORMAT_WORDS, &data)
    }

    /// Whether a client requested ICCCM IconicState.
    pub fn iconic_request(&self, event: Event) -> bool {
        matches!(event, Event::ClientMessage {
            kind, format: MESSAGE_FORMAT_WORDS, data, ..
        } if kind == self.change_state && data[0] == ICONIC_STATE)
    }

    pub fn delete_window(&self, connection: &mut Connection, window: u32, time: u32) -> Sequence {
        connection.client_message(
            window,
            0,
            window,
            self.protocols,
            [self.delete, time, 0, 0, 0],
        )
    }

    pub fn take_focus(&self, connection: &mut Connection, window: u32, time: u32) -> Sequence {
        connection.client_message(
            window,
            0,
            window,
            self.protocols,
            [self.take_focus, time, 0, 0, 0],
        )
    }

    pub fn surface_id(&self, event: Event) -> Option<(u32, u32)> {
        match event {
            Event::ClientMessage {
                window,
                kind,
                format: MESSAGE_FORMAT_WORDS,
                data,
            } if kind == self.surface_id => Some((window, data[0])),
            _ => None,
        }
    }

    /// xwayland-shell-v1 sends serial_lo and serial_hi in a ClientMessage.
    pub fn surface_serial_message(&self, event: Event) -> Option<(u32, u64)> {
        let Event::ClientMessage {
            window,
            kind,
            format: MESSAGE_FORMAT_WORDS,
            data,
        } = event
        else {
            return None;
        };

        if kind != self.surface_serial {
            return None;
        }

        let serial = u64::from(data[0]) | (u64::from(data[1]) << 32);

        (serial != 0).then_some((window, serial))
    }

    pub fn surface_serial(&self, property: &Property<'_>) -> Option<u64> {
        let is_single_cardinal = property.kind == ATOM_CARDINAL
            && property.format == FORMAT_WORDS
            && property.remaining == 0;

        if !is_single_cardinal {
            return None;
        }

        Some(u64::from_le_bytes(property.data.try_into().ok()?))
    }

    /// Read a named metadata property. Use Property::words for hints, atom lists,
    /// TRANSIENT_FOR and PID, Property::class for WM_CLASS, or data for titles.
    pub fn read(&self, connection: &mut Connection, window: u32, atom: u32) -> Sequence {
        let range = PropertyRange {
            offset: 0,
            length: METADATA_READ_WORDS,
        };

        connection.get_property(window, atom, 0, range, false)
    }
}
