//! In-process compositor fixture (feature `testing`, never in product builds).
//!
//! One test process holds the compositor `State` on a headless output (Vulkan, which
//! is lavapipe without a GPU), its Wayland display, and test clients connected over
//! socket pairs. Nothing blocks: [`Fixture::step`] advances the virtual clock, serves
//! every ready wakeup until none is left, and round-trips each client. Run one case
//! per process (nextest): the virtual clock page and Vulkan device are per process.

mod boot;
mod client;
mod clock;
mod external;
mod frame;
mod futex;

pub use client::{Client, Window, WindowId};
pub use external::LayerInfo;
pub use frame::Frame;

use crate::{State, backend, run::wake};
use std::{io, rc::Rc, time::Duration};
use stilra_sys::event::Poll;
use wayland_server::Display;

/// Wakeups served in one settle before the fixture calls the loop stuck.
const SETTLE_LIMIT: usize = 10_000;
/// Real time a settle waits for the clock helper to re-arm due timers.
const TIMER_REARM_LIMIT: Duration = Duration::from_secs(2);

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Boot settings; [`Default`] is one 1920x1080 output at 120 Hz with animations off.
pub struct Options {
    pub size: (i32, i32),
    pub refresh: u32,
    /// Compositor config text (the product's syntax).
    pub config: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: (1920, 1080),
            refresh: 120,
            config: "animations {\n enabled = no\n}\n".into(),
        }
    }
}

/// Index of a client in the fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientId(pub usize);

/// A mapped toplevel as the compositor lays it out, in output pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u32,
    pub app_id: Option<String>,
    /// Tile rectangle including the border: `[x, y, w, h]`.
    pub rect: [i32; 4],
    /// Client content inside the border: `[x, y, w, h]`.
    pub content: [i32; 4],
    pub floating: bool,
}

pub struct Fixture {
    state: State,
    display: Display<State>,
    poll: Rc<Poll>,
    headless: backend::headless::Events,
    clock: clock::Clock,
    refresh: u32,
    clients: Vec<Client>,
}

impl Fixture {
    /// Boots with [`Options::default`]. Panics on failure: this is test code.
    pub fn new() -> Self {
        Self::with_options(Options::default())
    }

    pub fn with_options(options: Options) -> Self {
        let mut fixture = boot::boot(options).expect("boot the in-process compositor");
        fixture.step(Duration::ZERO);

        fixture
    }

    /// Connects a new client over a socket pair and binds its globals.
    pub fn add_client(&mut self) -> ClientId {
        let (server, client) = std::os::unix::net::UnixStream::pair().expect("socket pair");
        let origin = crate::capture::policy::Origin::new(&server, &self.state.policy);
        self.display
            .handle()
            .insert_client(server, std::sync::Arc::new(origin))
            .expect("insert client");
        self.clients
            .push(Client::connect(client).expect("connect test client"));
        let id = ClientId(self.clients.len() - 1);
        self.roundtrip(id);

        id
    }

    pub fn client(&mut self, id: ClientId) -> &mut Client {
        &mut self.clients[id.0]
    }

    /// Advances the virtual clock by `dt`, serves every wakeup that is ready (timers
    /// due, client requests, frame callbacks, draws) until none is left, then
    /// round-trips every client twice (a configure can answer the first round trip).
    pub fn step(&mut self, dt: Duration) {
        self.clock.advance(dt).expect("advance the virtual clock");
        self.settle().expect("serve compositor wakeups");

        for _ in 0..2 {
            for index in 0..self.clients.len() {
                self.roundtrip(ClientId(index));
            }
        }
    }

    /// `wl_display.sync` on client `id`, serving the compositor until the reply lands.
    pub fn roundtrip(&mut self, id: ClientId) {
        let sync = self.clients[id.0].sync();

        for _ in 0..SETTLE_LIMIT {
            self.clients[id.0].dispatch().expect("client dispatch");
            self.settle().expect("serve compositor wakeups");
            self.clients[id.0].dispatch().expect("client dispatch");

            if self.clients[id.0].synced(sync) {
                return;
            }
        }

        panic!("client {id:?} round trip did not complete");
    }

    /// Serves ready wakeups until the poll is empty and no timer is due.
    fn settle(&mut self) -> Result<()> {
        for _ in 0..SETTLE_LIMIT {
            let token = match self.poll.try_wait()? {
                Some(token) => token,
                None if self.clock.timers_due()? => {
                    // The clock helper re-arms timers after a skip; wait for it.
                    let poll = &self.poll;
                    let clock = &self.clock;
                    clock::spin_until(TIMER_REARM_LIMIT, || {
                        !clock.timers_due().unwrap_or(false)
                            || poll.try_wait().ok().flatten().is_some()
                    });
                    continue;
                }
                None => return Ok(()),
            };

            self.serve(token)?;
            self.after_wakeup()?;
        }

        Err(io::Error::other("compositor wakeups did not settle").into())
    }

    /// The product loop's dispatch for the wakeups a headless, socketless session has.
    fn serve(&mut self, token: u64) -> Result<()> {
        let s = &mut self.state;

        match token {
            token if wake::owned(token) => wake::serve(s, token, &self.poll, self.refresh)?,
            5 => self.headless.tick(s, self.refresh)?,
            2 => {
                self.display.dispatch_clients(s)?;
                s.cleanup();
                s.update_dnd(0);
            }
            token if crate::input_devices::source::owns(token) => s.read_fake_input(token)?,
            token => panic!("fixture: no handler for wakeup token {token}"),
        }

        Ok(())
    }

    /// The product loop's tail after each wakeup: commits, draw, flush.
    fn after_wakeup(&mut self) -> Result<()> {
        let s = &mut self.state;
        s.schedule_commits()?;
        s.before_draw(&self.display.handle());
        let backends = (&mut None, &mut None, &mut self.headless);
        backend::draw(backends, (s, &self.poll), (false, false))?;
        s.schedule_diagnostics();
        s.flush_capture();
        State::flush_wayland(&mut self.display)?;
        s.settle_shm();

        Ok(())
    }

    /// Mapped toplevels, sorted by id.
    pub fn windows(&self) -> Vec<WindowInfo> {
        let s = &self.state;
        let mut windows: Vec<_> = s
            .surfaces
            .iter()
            .filter(|surface| surface.top.is_some() && surface.mapped)
            .filter_map(|surface| {
                let rect = surface.rect?;
                let content = surface.content();
                Some(WindowInfo {
                    id: surface.id,
                    app_id: surface.app_id.clone(),
                    rect: [rect.x, rect.y, rect.w, rect.h],
                    content: [content.x, content.y, content.w, content.h],
                    floating: s.model.floating(surface.id),
                })
            })
            .collect();
        windows.sort_by_key(|window| window.id);

        windows
    }

    /// The window with `app_id`; panics when none or several are mapped.
    pub fn window(&self, app_id: &str) -> WindowInfo {
        let mut matching = self
            .windows()
            .into_iter()
            .filter(|window| window.app_id.as_deref() == Some(app_id));
        let window = matching
            .next()
            .unwrap_or_else(|| panic!("no window {app_id}"));
        assert!(matching.next().is_none(), "several windows {app_id}");

        window
    }

    /// Surface id of the keyboard focus.
    pub fn focused(&self) -> Option<u32> {
        let focused = self.state.focused.as_ref()?;
        self.state
            .surfaces
            .iter()
            .find(|surface| &surface.obj == focused)
            .map(|surface| surface.id)
    }

    /// A key event (evdev code) at `time_ms`, as from a keyboard device.
    pub fn key(&mut self, time_ms: u32, key: u32, down: bool) {
        self.state.serial = self.state.serial.wrapping_add(1);
        self.state.key(time_ms, key, down);
    }

    /// Absolute pointer motion to output pixel `(x, y)` at `time_ms`.
    pub fn pointer_to(&mut self, time_ms: u32, (x, y): (f64, f64)) {
        self.state.serial = self.state.serial.wrapping_add(1);
        self.state.motion(time_ms, x, y);
    }

    /// A pointer button (evdev code, 272 = left) at `time_ms`.
    pub fn button(&mut self, time_ms: u32, button: u32, down: bool) {
        use wayland_server::protocol::wl_pointer::ButtonState;

        let value = if down {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        };
        self.state.serial = self.state.serial.wrapping_add(1);
        self.state.pointer_button(time_ms, button, value);
    }

    /// The latest presented frame, read from memory.
    pub fn frame(&mut self) -> Frame {
        frame::read(&mut self.state)
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}
