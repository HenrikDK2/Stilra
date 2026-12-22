//! Release only the input held by devices that lost permission or went away.
use crate::{capture::policy::access, input::ownership::Source, state::State};
use std::fs::File;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard;
use wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer;
use wayland_server::{Resource, protocol::wl_pointer::ButtonState};

#[derive(Default)]
pub(crate) struct VirtualInput {
    modifiers: Option<(Keyboard, [u32; 4])>,
    keymap: Option<(Keyboard, File, u32)>,
}

#[derive(Clone, Copy)]
pub(crate) enum Refresh {
    Disconnected,
    Policy,
    Lock,
}

impl Refresh {
    pub(crate) fn expires(&self, device: &impl Resource) -> bool {
        match self {
            Self::Disconnected => !device.is_alive(),
            Self::Policy => !device.client().as_ref().is_some_and(access::virtual_input),
            Self::Lock => true,
        }
    }
}

impl State {
    pub(super) fn virtual_key(&mut self, device: &Keyboard, time: u32, key: u32, down: bool) {
        let id = self.trace.next_input_id();
        self.source_key(
            (time, key, down),
            Source::Keyboard(device.clone()),
            (id, None),
            None,
        );
    }

    pub(super) fn virtual_button(
        &mut self,
        device: &Pointer,
        time: u32,
        button: u32,
        state: ButtonState,
    ) {
        self.source_button((time, button, state), Source::Pointer(device.clone()), None);
    }

    pub(super) fn virtual_modifiers(&mut self, device: &Keyboard, mods: [u32; 4]) {
        let saved = &mut self.seat.handlers.virtual_input.modifiers;
        let original = saved
            .as_ref()
            .map_or(self.seat.mods, |(_, original)| *original);
        *saved = Some((device.clone(), original));
        self.source_modifiers(mods);
    }

    pub(super) fn virtual_keymap(&mut self, device: &Keyboard, file: File, size: u32) {
        let Ok(sealed) = copy_sealed_keymap(&file, size) else {
            return;
        };
        let saved = &mut self.seat.handlers.virtual_input.keymap;
        if let Some((owner, ..)) = saved {
            *owner = device.clone();
        } else {
            let Ok(original) = self.seat.keymap.try_clone() else {
                return;
            };
            *saved = Some((device.clone(), original, self.seat.keymap_size));
        }
        self.set_keymap(sealed, size);
    }

    pub(crate) fn refresh_virtual_input(&mut self, reason: Refresh) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("wm-cleanup-skip-empty")
            && self.seat.handlers.ownership.keys.is_empty()
            && self.seat.handlers.ownership.buttons.is_empty()
            && self.seat.handlers.virtual_input.modifiers.is_none()
            && self.seat.handlers.virtual_input.keymap.is_none()
        {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
            return;
        }
        let seen = self.session.idle.input_seen;
        self.retire_sources(0, |source| source.expires(reason));
        let mut held = std::mem::take(&mut self.seat.handlers.virtual_input);
        if held
            .modifiers
            .as_ref()
            .is_some_and(|(device, _)| reason.expires(device))
            && let Some((_, original)) = held.modifiers.take()
        {
            self.source_modifiers(self.seat.restore_modifiers(original));
        }
        if held
            .keymap
            .as_ref()
            .is_some_and(|(device, ..)| reason.expires(device))
            && let Some((_, original, size)) = held.keymap.take()
        {
            self.set_keymap(original, size);
        }
        self.seat.handlers.virtual_input = held;
        self.session.idle.input_seen = seen;
    }
}

/// Upper bound on a client-supplied virtual XKB keymap (1 MiB).
const MAX_VIRTUAL_KEYMAP_BYTES: u32 = 1024 * 1024;

/// Copy `size` bytes from an untrusted client keymap fd into a compositor-owned
/// sealed anonymous file so clients mapping it cannot be `SIGBUS`'d by peer truncation.
fn copy_sealed_keymap(file: &File, size: u32) -> std::io::Result<File> {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::FileExt;

    #[stilra_unit::test]
    fn copy_sealed_keymap_rejects_zero_oversized_and_truncated_inputs() {
        let mut src = stilra_sys::memory::anonymous_file().unwrap();
        src.write_all(b"xkb_keymap {}").unwrap();

        assert!(copy_sealed_keymap(&src, 0).is_err());
        assert!(copy_sealed_keymap(&src, MAX_VIRTUAL_KEYMAP_BYTES + 1).is_err());
        assert!(copy_sealed_keymap(&src, 64).is_err());
    }

    #[stilra_unit::test]
    fn copy_sealed_keymap_isolates_from_source_truncation() {
        let payload = b"xkb_keymap { xkb_keycodes {}; }\0";
        let mut src = stilra_sys::memory::anonymous_file().unwrap();
        src.write_all(payload).unwrap();

        let mut sealed = copy_sealed_keymap(&src, payload.len() as u32).unwrap();
        src.set_len(0).unwrap();

        let mut read_back = vec![0u8; payload.len()];
        sealed.read_exact_at(&mut read_back, 0).unwrap();
        assert_eq!(read_back, payload);
        assert!(sealed.set_len(0).is_err());
        assert!(sealed.write_all(b"x").is_err());
    }
}
