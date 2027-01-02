//! Bound `wl_keyboard`s, the route each pressed key took, and focus moves.

mod pressed;
pub use pressed::{KeyLane, Pressed};

use wayland_server::{
    Resource,
    protocol::{
        wl_keyboard::{KeyState, WlKeyboard},
        wl_surface::WlSurface,
    },
};

use wm_core_api::trace::{Detail, Event, Trace};

/// Where a delivered key went.
pub enum KeyDispatch {
    Other,
    Focused,
    FocusHeld,
    Grabbed,
}

#[derive(Copy, Clone, Default, PartialEq, Eq)]
pub enum KeyRoute {
    #[default]
    Focus,
    ReloadedFocus,
    Binding,
    Pass,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Recipient {
    #[default]
    None,
    Focused(u32),
    Explicit(u32),
}

impl Recipient {
    fn id(self) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Focused(id) | Self::Explicit(id) => Some(id),
        }
    }
}

pub struct Keyboard {
    pub object: WlKeyboard,
    pub focused_presses: Pressed,
    // Surface receiving each routed press. Allocated only for configured seats.
    pub(crate) recipients: Option<Box<[Recipient; 768]>>,
}

impl Keyboard {
    pub fn new(object: WlKeyboard, routing: bool) -> Self {
        Self {
            object,
            focused_presses: Pressed::default(),
            recipients: routing.then(|| Box::new([Recipient::None; 768])),
        }
    }

    pub fn enable_routing(&mut self) {
        self.routes();
    }

    fn routes(&mut self) -> &mut [Recipient; 768] {
        self.recipients
            .get_or_insert_with(|| Box::new([Recipient::None; 768]))
    }

    /// Remembers who gets the release of the pressed `key`.
    pub(crate) fn route(&mut self, key: u32, recipient: Recipient) {
        self.routes()[key as usize] = recipient;
    }

    /// Records an edge only at the keyboard's active surface.
    pub(crate) fn focused_edge(
        &mut self,
        key: u32,
        down: bool,
        lane: KeyLane,
        focused: Option<&WlSurface>,
    ) -> bool {
        if !focused.is_some_and(|surface| self.serves(surface)) {
            return false;
        }
        self.focused_presses.update(key, down, lane)
    }

    pub fn holds(&self, key: u32, surface: &WlSurface) -> bool {
        self.serves(surface)
            && (self.focused_presses.held(key)
                || self.recipients.as_ref().is_some_and(|recipients| {
                    matches!(recipients[key as usize], Recipient::Explicit(_))
                }))
    }

    /// Focused copies obey leave and shared-lane pairing; explicit background
    /// routes keep their configured recipient independently of keyboard focus.
    pub(crate) fn release_recipient(
        &mut self,
        key: u32,
        focused: Option<&WlSurface>,
    ) -> Option<u32> {
        match std::mem::take(&mut self.recipients.as_mut()?[key as usize]) {
            Recipient::None => None,
            Recipient::Explicit(id) => Some(id),
            Recipient::Focused(id) => self
                .focused_edge(key, false, KeyLane::Seat, focused)
                .then_some(id),
        }
    }

    pub(crate) fn deliver<D: Detail>(
        &self,
        (id, focused): (u32, Option<&WlSurface>),
        (before, after): ([u32; 4], [u32; 4]),
        serial: u32,
        event: (u32, u32, KeyState),
        trace: &mut Trace<D>,
    ) {
        let (time, key, state) = event;

        let background = !focused.is_some_and(|s| self.object.id().same_client_as(&s.id()));
        if background {
            send_modifiers(&self.object, serial, before);
            trace.push(Event::Number("pass", id.into()));
        }

        self.object.key(serial, time, key, state);
        if background && before != after {
            send_modifiers(&self.object, serial, after);
        }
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

        let routed = |k: &Keyboard, key: usize| {
            let recipients = k.recipients.as_ref();
            recipients.is_some_and(|recipients| recipients[key].id() == Some(id))
        };

        for key in 0..768 {
            if routed(k, key)
                && let Some(id) = k.release_recipient(key as u32, focused)
            {
                *serial = serial.wrapping_add(1);
                k.deliver(
                    (id, focused),
                    (mods, mods),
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
    keyboards: &mut [Keyboard],
    serial: u32,
    mods: [u32; 4],
    old: Option<&WlSurface>,
    next: Option<&WlSurface>,
) {
    for keyboard in keyboards {
        if let Some(old) = old
            && keyboard.serves(old)
        {
            // Leave resets the client's logical keys. Enter below advertises
            // an empty pressed array, including moves within one client.
            keyboard.focused_presses = Pressed::default();
            if old.is_alive() {
                keyboard.object.leave(serial, old)
            }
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
