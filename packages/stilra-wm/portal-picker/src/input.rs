//! Seat input for the picker: shared seat events to toolkit-neutral reports.
use super::{
    session::{Event, State},
    surface::Kind,
    ui::input::{Key, Pointer},
};

use stilra_wlclient::{
    BUTTON_LEFT, KeyEvent, KeyMods, PointerEvent, Seat, SeatHandler,
    wayland_client::{Proxy, protocol::wl_surface::WlSurface},
};

stilra_wlclient::delegate_seat!(State);

impl SeatHandler for State {
    type Key = Kind;

    fn seat(&mut self) -> &mut Seat<Kind> {
        &mut self.seat
    }

    /// Each overlay surface carries its `Kind` as object data.
    fn focus_key(&self, surface: &WlSurface) -> Option<Kind> {
        surface.data::<Kind>().copied()
    }

    fn pointer_event(&mut self, kind: Kind, event: PointerEvent) {
        if kind == Kind::Color {
            let position = match event {
                PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                    Some(Event::ColorPosition(x, y, false))
                }
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed: true,
                    x,
                    y,
                } => Some(Event::ColorPosition(x, y, true)),
                _ => None,
            };
            if let Some(position) = position {
                self.events.push(position);
                return;
            }
        }
        let report = match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                Pointer::Move(x as i32, y as i32)
            }
            PointerEvent::Leave => Pointer::Leave,
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                x,
                y,
            } if pressed => Pointer::Down(x as i32, y as i32),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                x,
                y,
                ..
            } => Pointer::Up(x as i32, y as i32),
            PointerEvent::Scroll { .. } => Pointer::Scroll(event),
            // Other buttons only matter to the shortcut dialog's trigger recorder.
            PointerEvent::Button {
                button,
                pressed: true,
                ..
            } => {
                self.events.push(Event::Button(kind, button));
                return;
            }
            PointerEvent::Button { .. } | PointerEvent::Pinch { .. } => return,
        };

        self.events.push(Event::Pointer(kind, report));
    }

    fn modifiers_changed(&mut self, kind: Kind, mods: KeyMods) {
        if kind == Kind::Bind {
            // Keep wire order when a whole chord arrives in one dispatch.
            self.events.push(Event::BindModifiers(mods.held()));
        }
    }

    fn keyboard_leave(&mut self, kind: Kind) {
        self.modifiers_changed(kind, KeyMods::NONE);
    }

    fn key_event(&mut self, kind: Kind, event: KeyEvent) {
        // The shortcut recorder can use physical keys with no keysym.
        if event.sym == 0 && kind != Kind::Bind {
            return;
        }

        self.events.push(Event::Key(
            kind,
            Key {
                code: event.key,
                sym: event.sym,
                text: event.text,
                mods: event.mods,
            },
        ));
    }
}
