use super::*;
pub type Sequence = io::Result<u16>;
pub const ROOT_EVENTS: u32 = (1 << 19) | (1 << 20) | (1 << 22);
#[derive(Debug, Clone, Copy)]
pub struct Extension {
    pub opcode: u8,
    pub first_event: u8,
    pub first_error: u8,
}

impl Connection {
    pub fn grab_key(&mut self, window: u32, key: u8, modifiers: u16) -> Sequence {
        self.request(
            33,
            0,
            &[
                window,
                u32::from(modifiers) | (u32::from(key) << 16) | (1 << 24),
                1,
            ],
            &[],
        )
    }

    pub fn background_pixel(&mut self, window: u32, pixel: u32) -> Sequence {
        self.request(2, 0, &[window, 1 << 1, pixel], &[])
    }

    pub fn clear_window(&mut self, window: u32) -> Sequence {
        self.request(61, 0, &[window, 0, 0], &[])
    }

    pub fn select_input(&mut self, window: u32, mask: u32) -> Sequence {
        self.request(2, 0, &[window, 1 << 11, mask], &[])
    }

    pub fn configure_window(&mut self, window: u32, mask: u16, values: &[u32]) -> Sequence {
        if mask & !127 != 0 || mask.count_ones() as usize != values.len() {
            return Err(bad());
        }
        let mut args = [0; 9];
        args[0] = window;
        args[1] = mask.into();
        args[2..2 + values.len()].copy_from_slice(values);
        self.request(12, 0, &args[..2 + values.len()], &[])
    }

    pub fn create_window(&mut self, id: u32, parent: u32) -> Sequence {
        self.request(1, 0, &[id, parent, 0, 1 | (1 << 16), 1 << 16, 0, 0], &[])
    }

    pub fn set_override_redirect(&mut self, window: u32, enabled: bool) -> Sequence {
        self.request(2, 0, &[window, 1 << 9, enabled.into()], &[])
    }

    pub fn reparent_window(&mut self, window: u32, parent: u32, x: i16, y: i16) -> Sequence {
        let coordinates = u32::from(x as u16) | (u32::from(y as u16) << 16);
        self.request(7, 0, &[window, parent, coordinates], &[])
    }

    pub fn destroy_window(&mut self, id: u32) -> Sequence {
        self.request(4, 0, &[id], &[])
    }

    pub fn map_window(&mut self, id: u32) -> Sequence {
        self.request(8, 0, &[id], &[])
    }

    pub fn unmap_window(&mut self, id: u32) -> Sequence {
        self.request(10, 0, &[id], &[])
    }

    pub fn get_window_attributes(&mut self, id: u32) -> Sequence {
        self.request(3, 0, &[id], &[])
    }

    pub fn get_geometry(&mut self, id: u32) -> Sequence {
        self.request(14, 0, &[id], &[])
    }

    pub fn intern_atom(&mut self, name: &[u8], existing: bool) -> Sequence {
        self.request(
            16,
            existing.into(),
            &[u16::try_from(name.len()).map_err(|_| bad())?.into()],
            name,
        )
    }

    pub fn get_atom_name(&mut self, id: u32) -> Sequence {
        self.request(17, 0, &[id], &[])
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    pub fn get_property(
        &mut self,
        window: u32,
        atom: u32,
        kind: u32,
        offset: u32,
        length: u32,
        delete: bool,
    ) -> Sequence {
        self.request(
            20,
            delete.into(),
            &[window, atom, kind, offset, length],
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
        if !matches!(format, 8 | 16 | 32) || !data.len().is_multiple_of(format as usize / 8) {
            return Err(bad());
        }
        self.request(
            18,
            0,
            &[
                window,
                atom,
                kind,
                format.into(),
                (data.len() / (format as usize / 8)) as u32,
            ],
            data,
        )
    }

    pub fn delete_property(&mut self, w: u32, a: u32) -> Sequence {
        self.request(19, 0, &[w, a], &[])
    }

    pub fn set_input_focus(&mut self, w: u32, time: u32) -> Sequence {
        self.request(42, 1, &[w, time], &[])
    }

    pub fn get_input_focus(&mut self) -> Sequence {
        self.request(43, 0, &[], &[])
    }

    pub fn kill_client(&mut self, id: u32) -> Sequence {
        self.request(113, 0, &[id], &[])
    }

    pub fn send_event(&mut self, dest: u32, mask: u32, event: &[u8; 32]) -> Sequence {
        self.request(25, 0, &[dest, mask], event)
    }

    pub fn client_message(
        &mut self,
        dest: u32,
        mask: u32,
        window: u32,
        kind: u32,
        data: [u32; 5],
    ) -> Sequence {
        let mut b = [0; 32];
        b[..2].copy_from_slice(&[33, 32]);
        for (out, v) in b[4..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([window, kind].into_iter().chain(data))
        {
            out.copy_from_slice(&v.to_le_bytes())
        }
        self.send_event(dest, mask, &b)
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
        event[0] = 31;
        for (out, value) in event[4..24]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([time, requestor, selection, target, property])
        {
            *out = value.to_le_bytes();
        }
        self.send_event(requestor, 0, &event)
    }

    pub fn get_selection_owner(&mut self, a: u32) -> Sequence {
        self.request(23, 0, &[a], &[])
    }

    pub fn set_selection_owner(&mut self, owner: u32, a: u32, time: u32) -> Sequence {
        self.request(22, 0, &[owner, a, time], &[])
    }

    pub fn convert_selection(
        &mut self,
        requestor: u32,
        selection: u32,
        target: u32,
        property: u32,
        time: u32,
    ) -> Sequence {
        self.request(24, 0, &[requestor, selection, target, property, time], &[])
    }

    pub fn grab_server(&mut self) -> Sequence {
        self.request(36, 0, &[], &[])
    }

    pub fn ungrab_server(&mut self) -> Sequence {
        self.request(37, 0, &[], &[])
    }

    pub fn query_extension(&mut self, name: &[u8]) -> Sequence {
        self.request(
            98,
            0,
            &[u16::try_from(name.len()).map_err(|_| bad())?.into()],
            name,
        )
    }

    pub fn extension_version(&mut self, ext: Extension, major: u32, minor: u32) -> Sequence {
        self.request(ext.opcode, 0, &[major, minor], &[])
    }

    pub fn xfixes_select_selection_input(
        &mut self,
        ext: Extension,
        w: u32,
        selection: u32,
        mask: u32,
    ) -> Sequence {
        let seq = self.request(ext.opcode, 2, &[w, selection, mask], &[])?;
        self.fixes_event = Some(ext.first_event);
        Ok(seq)
    }

    pub fn composite_redirect_subwindows(
        &mut self,
        ext: Extension,
        w: u32,
        manual: bool,
    ) -> Sequence {
        self.request(ext.opcode, 2, &[w, manual.into()], &[])
    }
}
