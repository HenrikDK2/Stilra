//! Ordinary pointer grabs keep delivery paired across clients and cancellation.
use super::*;
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_compositor::WlCompositor, wl_pointer, wl_registry, wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};
use wayland_server::protocol::wl_pointer::ButtonState;

const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;

#[derive(Default)]
struct Probe {
    compositor: Option<WlCompositor>,
    buttons: Vec<(u32, bool)>,
}

delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: ignore WlSurface);

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => state.compositor = Some(registry.bind(name, 1, queue, ())),
                "wl_seat" => {
                    registry
                        .bind::<WlSeat, _, _>(name, 5, queue, ())
                        .get_pointer(queue, ());
                }
                _ => {}
            }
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
        if let wl_pointer::Event::Button {
            button,
            state: WEnum::Value(value),
            ..
        } = event
        {
            state
                .buttons
                .push((button, value == wl_pointer::ButtonState::Pressed));
        }
    }
}

struct Peer {
    connection: Connection,
    queue: EventQueue<Probe>,
    probe: Probe,
}

impl Peer {
    fn new(stream: UnixStream) -> Self {
        stream.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(stream).unwrap();
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        Self {
            connection,
            queue,
            probe: Probe::default(),
        }
    }

    fn dispatch(&mut self) {
        self.connection.flush().unwrap();
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("pointer dispatch failed: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
        self.connection.flush().unwrap();
    }
}

struct Pair {
    harness: PassHarness,
    clients: [Option<Peer>; 2],
    windows: [u32; 2],
    time: u32,
}

impl Pair {
    fn new() -> Self {
        let (harness, first) = PassHarness::new(false);
        let (server, second) = UnixStream::pair().unwrap();
        let origin = crate::capture::policy::Origin::new(&server, &harness.state.policy);
        harness
            .display
            .handle()
            .insert_client(server, Arc::new(origin))
            .unwrap();
        let mut pair = Self {
            harness,
            clients: [first, second].map(|stream| Some(Peer::new(stream))),
            windows: [0; 2],
            time: 0,
        };
        pair.pump();
        pair.pump();
        for index in 0..2 {
            let client = pair.clients[index].as_mut().unwrap();
            client
                .probe
                .compositor
                .as_ref()
                .unwrap()
                .create_surface(&client.queue.handle(), ());
            client.dispatch();
            pair.harness.dispatch_and_flush();
            let surface = pair.harness.state.surfaces.last_mut().unwrap();
            surface.rect = Some(Rect::new(index as i32 * 600, 0, 500, 500));
            pair.windows[index] = surface.id;
        }
        pair.pump();
        pair
    }

    fn pump(&mut self) {
        for client in self.clients.iter_mut().flatten() {
            client.dispatch();
        }
        self.harness.dispatch_and_flush();
        self.harness.state.cleanup();
        self.harness.flush_wayland();
        for client in self.clients.iter_mut().flatten() {
            client.dispatch();
        }
    }

    fn move_to(&mut self, client: usize) {
        let rect = self
            .harness
            .state
            .surfaces
            .iter()
            .find(|surface| surface.id == self.windows[client])
            .unwrap()
            .buffer_rect();
        self.time += 1;
        self.harness.state.motion(
            self.time,
            f64::from(rect.x + rect.w / 2),
            f64::from(rect.y + rect.h / 2),
        );
        self.pump();
    }

    fn button(&mut self, code: u32, down: bool) {
        self.time += 1;
        self.harness.state.pointer_button(
            self.time,
            code,
            if down {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
        );
        self.pump();
    }

    fn input(&mut self, client: usize) -> Vec<(u32, bool)> {
        std::mem::take(&mut self.clients[client].as_mut().unwrap().probe.buttons)
    }

    fn over(&self, client: usize) -> bool {
        self.harness.state.surfaces.iter().any(|surface| {
            surface.id == self.windows[client]
                && self.harness.state.hover.over.as_ref() == Some(&surface.obj)
        })
    }
}

#[test]
fn crossing_keeps_the_release_with_the_press_client() {
    let mut pair = Pair::new();
    pair.move_to(0);
    pair.button(LEFT, true);
    pair.move_to(1);
    pair.button(LEFT, false);
    assert_eq!(pair.input(0), [(LEFT, true), (LEFT, false)]);
    assert!(pair.input(1).is_empty());
    assert!(pair.over(1));
}

#[test]
fn intermediate_release_keeps_the_grab_until_the_last_button() {
    let mut pair = Pair::new();
    pair.move_to(0);
    pair.button(LEFT, true);
    pair.button(RIGHT, true);
    pair.move_to(1);
    pair.button(LEFT, false);
    assert_eq!(pair.input(0), [(LEFT, true), (RIGHT, true), (LEFT, false)]);
    assert!(pair.input(1).is_empty());
    assert!(pair.over(0));
    pair.button(RIGHT, false);
    assert_eq!(pair.input(0), [(RIGHT, false)]);
    assert!(pair.input(1).is_empty());
    assert!(pair.over(1));
}

#[test]
fn dead_press_client_cannot_leave_an_orphan_release() {
    let mut pair = Pair::new();
    pair.move_to(0);
    pair.button(LEFT, true);
    pair.move_to(1);
    pair.clients[0] = None;
    pair.pump();
    pair.move_to(1);
    pair.button(LEFT, false);
    assert!(pair.input(1).is_empty());
    pair.button(LEFT, true);
    pair.button(LEFT, false);
    assert_eq!(pair.input(1), [(LEFT, true), (LEFT, false)]);
}

#[test]
fn unmapped_press_surface_cannot_donate_its_release() {
    let mut pair = Pair::new();
    pair.move_to(0);
    pair.button(LEFT, true);
    let id = pair.windows[0];
    pair.harness
        .state
        .surfaces
        .iter_mut()
        .find(|surface| surface.id == id)
        .unwrap()
        .rect = None;
    pair.pump();
    pair.move_to(1);
    pair.button(LEFT, false);
    assert_eq!(pair.input(0), [(LEFT, true)]);
    assert!(pair.input(1).is_empty());
}

#[test]
fn exclusive_takeover_accepts_new_buttons_without_old_releases() {
    let mut pair = Pair::new();
    pair.move_to(0);
    pair.button(LEFT, true);
    pair.move_to(1);
    pair.harness.state.layer_pointer_mapped(true);
    pair.pump();
    assert!(pair.over(1));
    pair.button(RIGHT, true);
    pair.button(LEFT, false);
    pair.button(RIGHT, false);
    assert_eq!(pair.input(0), [(LEFT, true)]);
    assert_eq!(pair.input(1), [(RIGHT, true), (RIGHT, false)]);
}

#[test]
fn explicit_leave_cancels_the_old_button_delivery() {
    let mut pair = Pair::new();
    pair.move_to(0);
    pair.button(LEFT, true);
    pair.harness.state.pointer_leave();
    pair.move_to(1);
    pair.button(LEFT, false);
    assert_eq!(pair.input(0), [(LEFT, true)]);
    assert!(pair.input(1).is_empty());
}
