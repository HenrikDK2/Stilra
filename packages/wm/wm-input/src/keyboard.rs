//! Bound `wl_keyboard`s, the route each pressed key took, and focus moves.

use wayland_server::{
    Resource,
    protocol::{
        wl_keyboard::{KeyState, WlKeyboard},
        wl_surface::WlSurface,
    },
};

use wm_core::trace::{Detail, Event, Trace};

#[derive(Copy, Clone, Default, PartialEq, Eq)]
pub enum KeyRoute {
    #[default]
    Focus,
    ReloadedFocus,
    Binding,
    Pass,
}

pub struct Keyboard {
    pub object: WlKeyboard,
    pub focused_presses: [u64; 12],
    // Surface receiving each routed press. Allocated only for configured seats.
    pub(crate) recipients: Option<Box<[u32; 768]>>,
}

impl Keyboard {
    pub fn new(object: WlKeyboard, routing: bool) -> Self {
        Self {
            object,
            focused_presses: [0; 12],
            recipients: routing.then(|| Box::new([0; 768])),
        }
    }

    pub fn enable_routing(&mut self) {
        self.recipients.get_or_insert_with(|| Box::new([0; 768]));
    }

    pub(crate) fn deliver<D: Detail>(
        &self,
        (id, focused): (u32, Option<&WlSurface>),
        mods: [u32; 4],
        serial: u32,
        event: (u32, u32, KeyState),
        trace: &mut Trace<D>,
    ) {
        let (time, key, state) = event;

        if !focused.is_some_and(|s| self.object.id().same_client_as(&s.id())) {
            send_modifiers(&self.object, serial, mods);
            trace.push(Event::Number("pass", id.into()));
        }

        self.object.key(serial, time, key, state);
    }

    pub(crate) fn serves(&self, surface: &WlSurface) -> bool {
        self.object.id().same_client_as(&surface.id())
    }
}

/// Releases every key routed to window `id`, which is going away.
pub fn release_window<D: Detail>(
    keyboards: &mut [Keyboard],
    id: u32,
    serial: &mut u32,
    mods: [u32; 4],
    focused: Option<&WlSurface>,
    trace: &mut Trace<D>,
) {
    for k in keyboards {
        if k.recipients.is_none() {
            continue;
        }

        for key in 0..768 {
            let slot = &mut k.recipients.as_mut().unwrap()[key];

            if *slot == id {
                *slot = 0;
                *serial = serial.wrapping_add(1);
                k.deliver(
                    (id, focused),
                    mods,
                    *serial,
                    (0, key as u32, KeyState::Released),
                    trace,
                );
            }
        }
    }
}

/// Moves keyboard focus from `old` to `next`: leave, enter and current modifiers.
pub fn move_focus(
    keyboards: &[Keyboard],
    serial: u32,
    mods: [u32; 4],
    old: Option<&WlSurface>,
    next: Option<&WlSurface>,
) {
    for keyboard in keyboards {
        if let Some(old) = old
            && old.is_alive()
            && keyboard.serves(old)
        {
            keyboard.object.leave(serial, old)
        }

        if let Some(obj) = next
            && keyboard.serves(obj)
        {
            keyboard.object.enter(serial, obj, vec![]);
            send_modifiers(&keyboard.object, serial, mods);
        }
    }
}

/// `wl_keyboard.modifiers` from a `[depressed, latched, locked, group]` mask.
pub fn send_modifiers(keyboard: &WlKeyboard, serial: u32, mods: [u32; 4]) {
    let [depressed, latched, locked, group] = mods;
    keyboard.modifiers(serial, depressed, latched, locked, group)
}
