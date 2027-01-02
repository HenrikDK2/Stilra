use super::*;
use stilra_journey::testing::PassHarness;
use wm::internals::config::ConfigState as _;
use wm_lifecycle::cleanup::LifecycleCleanupState as _;

use std::os::fd::AsFd;

pub(super) type Peer = stilra_journey::testing::peer::Peer<Probe>;

pub(super) struct Fixture {
    pub harness: PassHarness,
    pub clients: Vec<Option<Peer>>,
}

impl Fixture {
    pub fn new() -> Self {
        let (harness, stream) = PassHarness::new(false);
        let mut fixture = Self {
            harness,
            clients: vec![Some(Peer::new(stream))],
        };
        fixture.permissions(true);
        fixture.initialize(0);
        fixture.focus(0);
        fixture
    }

    pub fn permissions(&mut self, allow: bool) {
        let path = std::env::current_exe().unwrap();
        let text = if allow {
            format!(
                "app {} {{\n virtual-input = allow\n input-method = allow\n}}\n",
                path.display()
            )
        } else {
            String::new()
        };
        let config = Config::parse(&text, Mods::SUPER).unwrap();
        self.harness
            .state
            .apply_apps(config.apps, Default::default());
    }

    pub fn peer(&mut self, index: usize) -> &mut Peer {
        self.clients[index].as_mut().unwrap()
    }

    pub fn add_peer(&mut self) -> usize {
        let client = stilra_journey::testing::peer::connect(
            &self.harness.display,
            &self.harness.state.consent.policy,
        );
        let index = self.clients.len();
        self.clients.push(Some(Peer::new(client)));
        self.initialize(index);
        index
    }

    fn initialize(&mut self, index: usize) {
        self.pump();
        let peer = self.peer(index);
        let queue = &peer.queue.handle();
        peer.probe.surface = Some(
            peer.bind_default::<WlCompositor>()
                .create_surface(queue, ()),
        );
        let seat = peer.bind_default::<WlSeat>();
        seat.get_keyboard(queue, ());
        seat.get_pointer(queue, ());
        self.pump();
        let surface = self.harness.state.surfaces.last_mut().unwrap();
        surface.rect = Some(Rect::new(index as i32 * 500, 0, 400, 400));
        let id = surface.id;
        self.peer(index).probe.window = id;
    }

    pub fn add_surface(&mut self, index: usize) -> u32 {
        let peer = self.peer(index);
        peer.bind_default::<WlCompositor>()
            .create_surface(&peer.queue.handle(), ());
        self.pump();
        let surface = self.harness.state.surfaces.last_mut().unwrap();
        surface.rect = Some(Rect::new(0, 500, 400, 400));
        surface.id
    }

    pub fn pump(&mut self) {
        stilra_journey::testing::peer::pump(&mut self.clients, || {
            self.harness.dispatch_and_flush();
            self.harness.state.cleanup();
            self.harness.flush_wayland();
        });
    }

    pub fn focus(&mut self, index: usize) {
        let id = self.peer(index).probe.window;
        self.harness.state.change_focus(Some(id));
        self.harness
            .state
            .motion(0, index as f64 * 500.0 + 100.0, 100.0);
        self.pump();
    }

    pub fn keyboard(&mut self, index: usize) -> VirtualKeyboard {
        let peer = self.peer(index);
        let keyboard = peer
            .bind_default::<KeyboardManager>()
            .create_virtual_keyboard(&peer.bind_default::<WlSeat>(), &peer.queue.handle(), ());
        let (keymap, size) = wm_input::keymap::sealed_us_keymap().unwrap();
        keyboard.keymap(1, keymap.as_fd(), size);
        self.pump();
        keyboard
    }

    pub fn pointer(&mut self, index: usize) -> VirtualPointer {
        let peer = self.peer(index);
        let pointer = peer
            .bind_default::<PointerManager>()
            .create_virtual_pointer(None, &peer.queue.handle(), ());
        self.pump();
        pointer
    }

    pub fn ime(&mut self) -> (usize, VirtualKeyboard, TextInput) {
        let index = self.add_peer();
        let peer = self.peer(index);
        let method = peer.bind_default::<MethodManager>().get_input_method(
            &peer.bind_default::<WlSeat>(),
            &peer.queue.handle(),
            (),
        );
        method.grab_keyboard(&peer.queue.handle(), ());
        let keyboard = self.keyboard(index);
        let input = self.text_input(0);
        (index, keyboard, input)
    }

    pub fn text_input(&mut self, index: usize) -> TextInput {
        let app = self.peer(index);
        let input = app.bind_default::<TextManager>().get_text_input(
            &app.bind_default::<WlSeat>(),
            &app.queue.handle(),
            (),
        );
        self.pump();
        input.enable();
        input.commit();
        self.pump();
        input
    }

    pub fn key(&mut self, key: u32, down: bool) {
        self.harness.state.key(1, key, down);
        self.pump();
    }

    pub fn button(&mut self, button: u32, down: bool) {
        use wayland_server::protocol::wl_pointer::ButtonState;
        self.harness.state.pointer_button(
            1,
            button,
            if down {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
        );
        self.pump();
    }

    pub fn keys(&mut self, index: usize) -> Vec<(u32, bool)> {
        std::mem::take(&mut self.peer(index).probe.keys)
    }

    pub fn buttons(&mut self, index: usize) -> Vec<(u32, bool)> {
        std::mem::take(&mut self.peer(index).probe.buttons)
    }
}
