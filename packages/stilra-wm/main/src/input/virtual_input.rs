//! Release only the input held by devices that lost permission or went away.
use super::ownership::{Refresh, Source, expires, source_expires};
use crate::input::keymap::KeymapState as _;
use crate::input::keymap::KeymapStateApi as _;
use crate::input::ownership::OwnershipState as _;
use crate::state::State;
use std::fs::File;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard;
use wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer;
use wayland_server::protocol::wl_pointer::ButtonState;

pub trait VirtualInputState {
    fn virtual_key(&mut self, device: &Keyboard, time: u32, key: u32, down: bool);

    fn virtual_button(&mut self, device: &Pointer, time: u32, button: u32, state: ButtonState);

    fn virtual_modifiers(&mut self, device: &Keyboard, mods: [u32; 4]);

    fn virtual_keymap(&mut self, device: &Keyboard, file: File, size: u32);

    fn refresh_virtual_input(&mut self, reason: Refresh);
}

impl VirtualInputState for State {
    fn virtual_key(&mut self, device: &Keyboard, time: u32, key: u32, down: bool) {
        let id = self.trace.next_input_id();
        self.source_key(
            (time, key, down),
            Source::Keyboard(device.clone()),
            (id, None),
            None,
        );
    }

    fn virtual_button(&mut self, device: &Pointer, time: u32, button: u32, state: ButtonState) {
        self.source_button((time, button, state), Source::Pointer(device.clone()), None);
    }

    fn virtual_modifiers(&mut self, device: &Keyboard, mods: [u32; 4]) {
        let held = &mut self.seat.handlers.virtual_input;
        held.hold_modifiers(device, self.seat.mods);
        self.source_modifiers(mods);
    }

    fn virtual_keymap(&mut self, device: &Keyboard, file: File, size: u32) {
        let Ok(sealed) = copy_sealed_keymap(&file, size) else {
            return;
        };

        let saved = self.seat.handlers.virtual_input.hold_keymap(device, || {
            let original = self.seat.keymap.try_clone().ok()?;
            Some((original, self.seat.keymap_size))
        });

        if saved {
            self.set_keymap(sealed, size);
        }
    }

    fn refresh_virtual_input(&mut self, reason: Refresh) {
        if self.seat.handlers.ownership.keys.is_empty()
            && self.seat.handlers.ownership.buttons.is_empty()
            && self.seat.handlers.virtual_input.is_empty()
        {
            return;
        }
        let seen = self.session.idle.input_seen;
        self.retire_sources(0, |source| source_expires(source, reason));
        let mut held = std::mem::take(&mut self.seat.handlers.virtual_input);

        if let Some(original) = held.take_modifiers_if(|device| expires(reason, device)) {
            self.source_modifiers(self.seat.restore_modifiers(original));
        }

        if let Some((original, size)) = held.take_keymap_if(|device| expires(reason, device)) {
            self.set_keymap(original, size);
        }

        self.seat.handlers.virtual_input = held;
        self.session.idle.input_seen = seen;
    }
}

/// Upper bound on a client-supplied virtual XKB keymap (1 MiB).
pub const MAX_VIRTUAL_KEYMAP_BYTES: u32 = 1024 * 1024;

/// Copy `size` bytes from an untrusted client keymap fd into a compositor-owned
/// sealed anonymous file so clients mapping it cannot be `SIGBUS`'d by peer truncation.
pub fn copy_sealed_keymap(file: &File, size: u32) -> std::io::Result<File> {
    use std::io::{Error, ErrorKind, Write};
    use std::os::unix::fs::FileExt;

    if size == 0 || size > MAX_VIRTUAL_KEYMAP_BYTES {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid keymap size"));
    }

    let mut bytes = vec![0u8; size as usize];
    file.read_exact_at(&mut bytes, 0)?;

    let mut sealed = stilra_sys::memory::anonymous_file()?;
    sealed.write_all(&bytes)?;
    stilra_sys::memory::seal(&sealed)?;

    Ok(sealed)
}
