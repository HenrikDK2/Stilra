use std::collections::{BTreeMap, BTreeSet};
pub(super) use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_keyboard, wl_pointer, wl_registry, wl_seat::WlSeat,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
pub(super) use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1 as InhibitManager,
    zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1 as Inhibitor,
};
pub(super) use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3 as TextManager,
    zwp_text_input_v3::ZwpTextInputV3 as TextInput,
};
pub(super) use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_keyboard_grab_v2::{self as grab, ZwpInputMethodKeyboardGrabV2 as Grab},
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as MethodManager,
        zwp_input_method_v2::ZwpInputMethodV2 as Method,
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as KeyboardManager,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as VirtualKeyboard,
    },
};
pub(super) use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as PointerManager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as VirtualPointer,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Wire {
    Enter,
    Leave,
    Key(u32, bool),
    Modifiers([u32; 4]),
}

#[derive(Default)]
pub(super) struct Probe {
    pub globals: BTreeMap<String, u32>,
    pub keys: Vec<(u32, bool)>,
    pub buttons: Vec<(u32, bool)>,
    pub grabbed: Vec<(u32, bool)>,
    pub events: Vec<Wire>,
    pub grab_events: Vec<Wire>,
    pub forward: Option<VirtualKeyboard>,
    pub pointer_serial: u32,
    pub drag_enters: usize,
    pub drag_drops: usize,
    pub drag_leaves: usize,
    pub keymap_size: u32,
    pub axis_stops: usize,
    /// Explicit configured background-key routing is a separate legacy contract.
    pub background_keys: bool,
    focus: Option<WlSurface>,
    pressed: BTreeSet<u32>,
}

delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: ignore TextManager);
delegate_noop!(Probe: ignore TextInput);
delegate_noop!(Probe: ignore MethodManager);
delegate_noop!(Probe: ignore Method);
delegate_noop!(Probe: ignore KeyboardManager);
delegate_noop!(Probe: ignore VirtualKeyboard);
delegate_noop!(Probe: ignore PointerManager);
delegate_noop!(Probe: ignore InhibitManager);
delegate_noop!(Probe: ignore Inhibitor);
delegate_noop!(Probe: ignore VirtualPointer);

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            state.globals.insert(interface, name);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { size, .. } => state.keymap_size = size,
            wl_keyboard::Event::Enter { surface, keys, .. } => {
                assert!(state.focus.replace(surface).is_none());
                assert!(keys.is_empty(), "fixture uses the empty-enter policy");
                state.pressed.clear();
                state.events.push(Wire::Enter);
            }
            wl_keyboard::Event::Leave { surface, .. } => {
                assert_eq!(state.focus.take(), Some(surface));
                state.pressed.clear();
                state.events.push(Wire::Leave);
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(value),
                ..
            } => {
                let down = value == wl_keyboard::KeyState::Pressed;
                assert!(
                    state.focus.is_some() || state.background_keys,
                    "key event without keyboard focus"
                );
                assert!(
                    if down {
                        state.pressed.insert(key)
                    } else {
                        state.pressed.remove(&key)
                    },
                    "unpaired key edge: {key}, down={down}"
                );
                state.keys.push((key, down));
                state.events.push(Wire::Key(key, down));
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => state.events.push(Wire::Modifiers([
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            ])),
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_pointer::Event::AxisStop { .. }) {
            state.axis_stops += 1;
        }
        if let wl_pointer::Event::Button {
            serial,
            button,
            state: WEnum::Value(value),
            ..
        } = event
        {
            state.pointer_serial = serial;
            state
                .buttons
                .push((button, value == wl_pointer::ButtonState::Pressed));
        }
    }
}

impl Dispatch<Grab, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &Grab,
        event: grab::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let grab::Event::Modifiers {
            mods_depressed,
            mods_latched,
            mods_locked,
            group,
            ..
        } = event
        {
            state.grab_events.push(Wire::Modifiers([
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            ]));
        }
        if let grab::Event::Key {
            time,
            key,
            state: WEnum::Value(value),
            ..
        } = event
        {
            let down = value == wl_keyboard::KeyState::Pressed;
            state.grabbed.push((key, down));
            state.grab_events.push(Wire::Key(key, down));
            if let Some(keyboard) = &state.forward {
                keyboard.key(time, key, u32::from(down));
            }
        }
    }
}
