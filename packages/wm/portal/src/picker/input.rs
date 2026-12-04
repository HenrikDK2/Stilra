//! Seat input: keyboard (keymap lookup) and pointer reports for `State`.
use super::{
    session::{Event, State},
    surface::Kind,
    ui::input::{Key, Pointer},
};

use shared_keymap::{Keymap, Modifier, ModifierState};
use std::{os::fd::OwnedFd, os::unix::fs::FileExt};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::{
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_seat::{self, WlSeat},
        wl_surface::WlSurface,
    },
};

/// wm's own US layout, used when the compositor's keymap text cannot be
/// compiled (for example `include`-based keymaps sent by test keyboards).
const FALLBACK_KEYMAP: &str = include_str!("../../../../wm/compositor/src/us.xkb");

/// Devices and the keyboard/pointer focus bookkeeping of one seat.
#[derive(Default)]
pub struct Seat {
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    keymap: Option<Keymap>,
    modifiers: ModifierState,
    keyboard_focus: Option<Kind>,
    pointer_focus: Option<Kind>,
    position: (i32, i32),
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };

        if capabilities.contains(wl_seat::Capability::Keyboard) && state.seat.keyboard.is_none() {
            state.seat.keyboard = Some(seat.get_keyboard(queue, ()));
        }

        if capabilities.contains(wl_seat::Capability::Pointer) && state.seat.pointer.is_none() {
            state.seat.pointer = Some(seat.get_pointer(queue, ()));
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { fd, size, .. } => state.load_keymap(fd, size as usize),
            wl_keyboard::Event::Enter { surface, .. } => {
                state.seat.keyboard_focus = state.kind_of(&surface);
            }
            wl_keyboard::Event::Leave { .. } => state.seat.keyboard_focus = None,
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                state.seat.modifiers = ModifierState {
                    depressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                };
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => state.press(key),
            _ => {}
        }
    }
}

impl State {
    fn load_keymap(&mut self, fd: OwnedFd, size: usize) {
        let mut bytes = vec![0; size];

        // The sender's write position is shared with this descriptor: read at offset 0.
        if std::fs::File::from(fd).read_exact_at(&mut bytes, 0).is_ok() {
            let text = bytes.strip_suffix(&[0]).unwrap_or(&bytes);

            self.seat.keymap = Keymap::from_bytes(text)
                .ok()
                .filter(has_escape)
                .or_else(|| Keymap::parse(FALLBACK_KEYMAP).ok());
        }
    }

    fn press(&mut self, key: u32) {
        let (Some(kind), Some(keymap)) = (self.seat.keyboard_focus, &self.seat.keymap) else {
            return;
        };

        let Some(lookup) = keymap.lookup(key, &self.seat.modifiers) else {
            return;
        };

        self.events.push(Event::Key(
            kind,
            Key {
                sym: lookup.keysym,
                text: lookup.text,
                ctrl: keymap.is_active(Modifier::Control, &self.seat.modifiers),
                shift: keymap.is_active(Modifier::Shift, &self.seat.modifiers),
            },
        ));
    }

    /// Overlay a surface object belongs to, by surface identity.
    fn kind_of(&self, surface: &WlSurface) -> Option<Kind> {
        surface.data::<Kind>().copied()
    }
}

/// A keymap that cannot type Escape was not really compiled (unresolved includes).
fn has_escape(keymap: &Keymap) -> bool {
    keymap
        .lookup(KEY_ESCAPE, &ModifierState::default())
        .is_some()
}

const KEY_ESCAPE: u32 = 1;
const BUTTON_LEFT: u32 = 0x110;

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(report) = state.pointer_report(event) else {
            return;
        };

        if let Some(kind) = state.seat.pointer_focus {
            state.events.push(Event::Pointer(kind, report));
        }
    }
}

impl State {
    /// Pointer events as toolkit-neutral reports; tracks focus and position.
    fn pointer_report(&mut self, event: wl_pointer::Event) -> Option<Pointer> {
        match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                self.seat.pointer_focus = self.kind_of(&surface);
                self.seat.position = (surface_x as i32, surface_y as i32);

                Some(Pointer::Move(self.seat.position.0, self.seat.position.1))
            }
            wl_pointer::Event::Leave { .. } => Some(Pointer::Leave),
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                self.seat.position = (surface_x as i32, surface_y as i32);

                Some(Pointer::Move(self.seat.position.0, self.seat.position.1))
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(state),
                ..
            } if button == BUTTON_LEFT => {
                let (x, y) = self.seat.position;

                Some(if state == wl_pointer::ButtonState::Pressed {
                    Pointer::Down(x, y)
                } else {
                    Pointer::Up(x, y)
                })
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => Some(Pointer::Scroll(value as i32)),
            _ => None,
        }
    }
}
