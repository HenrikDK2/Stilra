//! Private socket pairs against the real Wayland globals and request dispatch.
use std::collections::BTreeMap;
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    protocol::{wl_registry, wl_seat::WlSeat},
};
use wayland_server::Display;
use wm::testing::internals::config::ConfigState as _;
use wm_core::{config::Config, keymap::Mods};
use wm_state::State;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    selections: clipboard::Selections,
    unavailable: usize,
    activations: usize,
    keys: usize,
    repeats: Vec<(i32, i32)>,
    pointer_events: Vec<virtual_pointer::Recorded>,
}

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
delegate_noop!(Probe: ignore WlSeat);

struct TestSeat {
    display: Display<State>,
    state: State,
    client: Connection,
    queue: EventQueue<Probe>,
    probe: Probe,
    registry: wl_registry::WlRegistry,
}

impl TestSeat {
    fn new(approval: &str) -> Self {
        let (harness, client) = wm::testing::PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let client = Connection::from_socket(client).unwrap();
        let queue = client.new_event_queue();
        let registry = client.display().get_registry(&queue.handle(), ());
        let mut seat = Self {
            display,
            state,
            client,
            queue,
            registry,
            probe: Probe::default(),
        };
        seat.configure(approval);
        seat.pump();
        seat
    }

    fn configure(&mut self, approval: &str) {
        let path = std::env::current_exe().unwrap();
        let text = if approval.is_empty() {
            String::new()
        } else {
            format!("app {} {{\n {approval} = allow\n}}\n", path.display())
        };
        let config = Config::parse(&text, Mods::SUPER).unwrap();
        self.state.apply_apps(config.apps, Default::default());
    }

    fn bind<P: Proxy + 'static>(&self) -> P
    where
        Probe: Dispatch<P, ()>,
    {
        let name = self.probe.globals[P::interface().name];
        self.registry.bind(name, 1, &self.queue.handle(), ())
    }

    fn pump(&mut self) {
        self.client.flush().unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        wm::testing::wayland::dispatch_available(&mut self.queue, &mut self.probe)
            .unwrap_or_else(|error| panic!("dispatch failed: {error}"));
    }
}

pub(crate) mod virtual_input {
    use super::*;
    use wayland_protocols::ext::session_lock::v1::client::{
        ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
        ext_session_lock_v1::ExtSessionLockV1 as Lock,
    };
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as KeyboardManager,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard,
    };
    use wayland_protocols_wlr::virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as PointerManager,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
    };
    use wm::testing::internals::input::keys::KeyEntryState as _;
    noop_core!(Probe: KeyboardManager, Keyboard, PointerManager, Pointer, LockManager, Lock);

    #[stilra_unit::test]
    fn dropping_virtual_modifiers_uses_current_physical_keys() {
        for initially_held in [true, false] {
            let mut seat = TestSeat::new("virtual-input");
            let q = &seat.queue.handle();
            let keyboard = seat.bind::<KeyboardManager>().create_virtual_keyboard(
                &seat.bind::<WlSeat>(),
                q,
                (),
            );
            if initially_held {
                seat.state.key(1, 29, true);
            }
            keyboard.modifiers(1, 0, 0, 0);
            seat.pump();
            seat.state.key(2, 29, !initially_held);
            seat.configure("");
            let expected = if initially_held { 0 } else { 4 };
            assert_eq!(seat.state.seat.mods[0], expected);
        }
    }

    #[stilra_unit::test]
    fn revocation_releases_held_virtual_buttons_and_modifiers() {
        use wayland_client::protocol::wl_pointer::ButtonState;
        let mut seat = TestSeat::new("virtual-input");
        let q = &seat.queue.handle();
        let keyboard =
            seat.bind::<KeyboardManager>()
                .create_virtual_keyboard(&seat.bind::<WlSeat>(), q, ());
        let pointer = seat
            .bind::<PointerManager>()
            .create_virtual_pointer(None, q, ());
        keyboard.key(1, 42, 1);
        keyboard.modifiers(1, 0, 0, 0);
        pointer.button(1, 272, ButtonState::Pressed);
        seat.pump();
        assert!(seat.state.seat.pressed[42]);
        assert_eq!(seat.state.seat.pointer_focus.buttons_held, 1);
        seat.state.session.idle.input_seen = false;
        seat.configure("");
        assert!(!seat.state.seat.pressed[42]);
        assert_eq!(seat.state.seat.mods[0], 0);
        assert_eq!(seat.state.seat.pointer_focus.buttons_held, 0);
        assert!(!seat.state.session.idle.input_seen);
    }

    #[stilra_unit::test]
    fn virtual_input_defaults_to_hidden_and_rechecks_held_objects() {
        let ordinary = TestSeat::new("");
        assert!(
            !ordinary
                .probe
                .globals
                .contains_key(KeyboardManager::interface().name)
        );
        assert!(
            !ordinary
                .probe
                .globals
                .contains_key(PointerManager::interface().name)
        );
        let mut seat = TestSeat::new("virtual-input");
        let q = &seat.queue.handle();
        let keyboard =
            seat.bind::<KeyboardManager>()
                .create_virtual_keyboard(&seat.bind::<WlSeat>(), q, ());
        let pointer = seat
            .bind::<PointerManager>()
            .create_virtual_pointer(None, q, ());
        keyboard.key(1, 48, 1);
        pointer.motion(1, 7., 8.);
        seat.pump();
        assert!(seat.state.session.idle.input_seen);
        assert!(seat.state.seat.pressed[48]);
        keyboard.key(2, 48, 0);
        seat.pump();
        assert!(!seat.state.seat.pressed[48]);
        for locked in [false, true] {
            if locked {
                seat.configure("virtual-input");
                let _lock = seat.bind::<LockManager>().lock(q, ());
                seat.pump();
                assert!(seat.state.session.lock.locked());
            } else {
                seat.configure("");
            }
            seat.state.session.idle.input_seen = false;
            let position = seat.state.pointer.hover.position;
            pointer.motion(3, 10., 12.);
            keyboard.key(3, 48, 1);
            seat.pump();
            assert!(!seat.state.session.idle.input_seen);
            assert!(!seat.state.seat.pressed[48]);
            assert_eq!(seat.state.pointer.hover.position, position);
        }
    }
}
pub(crate) mod clipboard;
pub(crate) mod input_method;
pub(crate) mod virtual_pointer;
