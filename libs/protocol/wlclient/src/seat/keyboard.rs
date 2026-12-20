//! `wl_keyboard` events: keymap, modifiers, key presses and repeat.

use std::{os::fd::OwnedFd, os::unix::fs::FileExt};

use stilra_keymap::{Modifier, ModifierState, RepeatInfo};
use stilra_sys::time::monotonic_ns;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::wl_keyboard::{self, WlKeyboard},
};

use super::keymap_slot::KeymapSlot;
use super::{KeyEvent, KeyMods, KeyboardMode, Seat, SeatHandler};

/// Largest keymap text accepted from the compositor.
const MAX_KEYMAP_BYTES: u32 = 4 * 1024 * 1024;

/// Keymap, modifiers and repeat state of the seat's keyboard.
#[derive(Default)]
pub(super) struct Keys {
    keymap: KeymapSlot,
    modifiers: ModifierState,
    repeat_info: RepeatInfo,

    /// The key being repeated and when its next repeat is due.
    held: Option<(u32, u64)>,
}

impl Keys {
    fn load_keymap(&mut self, fd: OwnedFd, size: u32) {
        let file = std::fs::File::from(fd);
        let readable = size <= MAX_KEYMAP_BYTES
            && file
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() >= u64::from(size));

        if !readable {
            return;
        }

        let mut bytes = vec![0; size as usize];

        // The sender's write position is shared with this descriptor: read at offset 0.
        if file.read_exact_at(&mut bytes, 0).is_err() {
            return;
        }

        self.keymap = KeymapSlot::compile(bytes);
    }

    /// Modifiers in effect (depressed, latched or locked) as app-facing flags.
    pub(super) fn mods(&mut self) -> KeyMods {
        let keymap = self.keymap.get();

        [
            (Modifier::Shift, KeyMods::SHIFT),
            (Modifier::Control, KeyMods::CTRL),
            (Modifier::Alt, KeyMods::ALT),
            (Modifier::Logo, KeyMods::LOGO),
            (Modifier::CapsLock, KeyMods::CAPS),
        ]
        .into_iter()
        .filter(|&(modifier, _)| {
            keymap.is_some_and(|keymap| keymap.is_active(modifier, &self.modifiers))
        })
        .fold(KeyMods::NONE, |all, (_, flag)| all.with(flag))
    }

    fn event(&mut self, key: u32, repeated: bool) -> KeyEvent {
        let lookup = self
            .keymap
            .get()
            .and_then(|keymap| keymap.lookup(key, &self.modifiers));

        KeyEvent {
            key,
            sym: lookup.map_or(0, |lookup| lookup.keysym),
            text: lookup.and_then(|lookup| lookup.text),
            mods: self.mods(),
            repeated,
        }
    }

    /// Starts repeating `key` after the repeat delay if the keymap says it repeats.
    fn hold(&mut self, key: u32) {
        let repeats = self.keymap.get().is_some_and(|keymap| keymap.repeats(key));
        let delay = self.repeat_info.delay().as_nanos() as u64;

        self.held = (repeats && self.repeat_info.interval().is_some())
            .then(|| (key, monotonic_ns() + delay));
    }

    fn set_repeat_info(&mut self, info: RepeatInfo) {
        if info.interval().is_none() {
            self.release_all();
        }
        self.repeat_info = info;
    }

    pub(super) fn release_all(&mut self) {
        self.held = None;
    }

    pub(super) fn next_repeat(&self) -> Option<u64> {
        self.held.map(|(_, due)| due)
    }

    /// The repeat due at `now`, rescheduling the next one.
    pub(super) fn take_repeat(&mut self, now: u64) -> Option<KeyEvent> {
        let (key, due) = self.held?;

        if due > now {
            return None;
        }

        let interval = self.repeat_info.interval()?.as_nanos() as u64;

        // A late wakeup skips missed repeats instead of bursting.
        self.held = Some((key, (due + interval).max(now + 1)));

        Some(self.event(key, true))
    }
}

impl<D> Dispatch<WlKeyboard, (), D> for Seat<D::Key>
where
    D: SeatHandler + Dispatch<WlKeyboard, ()>,
{
    fn event(
        app: &mut D,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { fd, size, .. }
                if app.seat().wants.keyboard != KeyboardMode::Raw =>
            {
                app.seat().keys.load_keymap(fd, size);
            }

            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } if app.seat().wants.keyboard != KeyboardMode::Raw => {
                app.seat().keys.modifiers = ModifierState {
                    depressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                };

                if let Some(key) = app.seat().keyboard_focus {
                    let mods = app.seat().keys.mods();
                    app.modifiers_changed(key, mods);
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                app.seat().keys.set_repeat_info(RepeatInfo { rate, delay });
            }
            wl_keyboard::Event::Enter { surface, .. } => {
                let key = app.focus_key(&surface);

                app.seat().keyboard_focus = key;
                app.seat().keys.release_all();
            }
            wl_keyboard::Event::Leave { .. } => {
                if let Some(key) = app.seat().keyboard_focus {
                    app.keyboard_leave(key);
                }

                let seat = app.seat();

                seat.keyboard_focus = None;
                seat.keys.release_all();
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(state),
                ..
            } => {
                let seat = app.seat();
                seat.serial = serial;

                if state == wl_keyboard::KeyState::Released {
                    if seat.keys.held.is_some_and(|(held, _)| held == key) {
                        seat.keys.release_all();
                    }

                    return;
                }

                let Some(focus) = seat.keyboard_focus else {
                    return;
                };

                seat.press_serial = serial;
                let event = seat.keys.event(key, false);

                if seat.wants.keyboard == KeyboardMode::Repeat {
                    seat.keys.hold(key);
                }

                app.key_event(focus, event);
            }
            _ => {}
        }
    }
}

#[test]
fn disabling_repeat_clears_an_armed_key_until_another_press() {
    for rate in [0, -1] {
        let mut keys = Keys {
            held: Some((30, 100)),
            ..Keys::default()
        };
        keys.set_repeat_info(RepeatInfo { rate, delay: 500 });
        assert!(keys.take_repeat(101).is_none());
        assert_eq!(keys.next_repeat(), None);
        keys.set_repeat_info(RepeatInfo::default());
        assert_eq!(keys.next_repeat(), None);
    }
}
