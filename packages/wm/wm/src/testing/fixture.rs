//! The in-process [`Control`]: compositor `State`, display, clients and the loop that
//! serves them. Nothing blocks except a due timer the kernel is about to fire.

use super::{AnimationState, Client, Control, Frame, Input, WindowInfo};
use super::{boot, clock, frame, hdr, input, query};
use crate::{State, backend, run::wake};
use std::{io, rc::Rc, time::Duration};
use stilra_sys::event::Poll;
use wayland_server::Display;

/// Wakeups served in one settle before the fixture calls the loop stuck.
const SETTLE_LIMIT: usize = 10_000;
/// One blocking wait for a due timer's expiry, in milliseconds.
const DUE_WAIT_MS: i32 = 1;
/// Waits for due timers in one settle before the fixture calls a timer lost.
const DUE_WAIT_LIMIT: usize = 2_000;

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Boot settings; [`Default`] is one 1920x1080 output at 120 Hz with animations off.
pub struct Options {
    pub size: (i32, i32),
    pub refresh: u32,
    /// Compositor config text (the product's syntax).
    pub config: String,
    /// Headless outputs side by side, each `size`; names `WM-1`, `WM-2`, ...
    pub outputs: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: (1920, 1080),
            refresh: 120,
            config: "animations {\n enabled = no\n}\n".into(),
            outputs: 1,
        }
    }
}

/// Index of a client in the fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientId(pub usize);

pub struct Fixture {
    pub(super) state: State,
    pub(super) display: Display<State>,
    pub(super) poll: Rc<Poll>,
    pub(super) headless: backend::headless::Events,
    pub(super) clock: clock::Clock,
    pub(super) devices: input::Devices,
    pub(super) refresh: u32,
    pub(super) clients: Vec<Client>,
    pub(super) hdr: hdr::Hooks,
    pub(super) xserver: Option<crate::xwayland::Server>,
}

impl Fixture {
    /// Boots with [`Options::default`]. Panics on failure: this is test code.
    pub fn new() -> Self {
        Self::with_options(Options::default())
    }

    pub fn with_options(options: Options) -> Self {
        let mut fixture = boot::boot(options).expect("boot the in-process compositor");
        fixture.advance(Duration::ZERO);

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
        let mut due_waits = 0;

        for _ in 0..SETTLE_LIMIT {
            let token = match self.poll.try_wait()? {
                Some(token) => token,
                // A due timer or background SHM copy is about to wake the poll; block until it does.
                None if self.clock.timers_due()? || self.state.shm_copies.any_in_flight() => {
                    due_waits += 1;

                    if due_waits > DUE_WAIT_LIMIT {
                        return Err(io::Error::other("a due timer never fired").into());
                    }

                    match self.poll.wait_timeout(DUE_WAIT_MS)? {
                        Some(token) => token,
                        None => continue,
                    }
                }
                None => return Ok(()),
            };

            let serial = self.state.serial;
            self.serve(token)?;
            self.after_dispatch(serial)?;
        }

        Err(io::Error::other("compositor wakeups did not settle").into())
    }

    /// The product loop's dispatch for the wakeups a headless, socketless session has.
    pub(super) fn serve(&mut self, token: u64) -> Result<()> {
        // Match the product loop: fence and timer tokens near u64::MAX must
        // reach State before Xwayland's open-ended clipboard transfer range.
        if wake::owned(token) {
            wake::serve(&mut self.state, token, &self.poll, self.refresh)?;
        } else if !super::xwayland::serve(self, token)? {
            let s = &mut self.state;

            match token {
                5 => self.headless.tick(s, self.refresh)?,
                token if hdr::Hooks::owns(token) => self.hdr.fired()?,
                2 => {
                    s.batch_motion(|state| self.display.dispatch_clients(state))?;
                    s.cleanup();
                    s.update_dnd(0);
                }
                token if crate::input_devices::source::owns(token) => s.read_fake_input(token)?,
                token => panic!("fixture: no handler for wakeup token {token}"),
            }
        }

        super::xwayland::update(self, token)
    }

    pub(super) fn after_wakeup(&mut self) -> Result<()> {
        self.after_dispatch(self.state.serial)
    }

    /// The product loop's tail after each wakeup (and injected input).
    fn after_dispatch(&mut self, serial: u32) -> Result<()> {
        self.hdr.step(&mut self.state, &self.poll);
        let s = &mut self.state;
        s.schedule_commits()?;
        s.before_draw(&self.display.handle());
        let backends = (&mut None, &mut self.headless);
        let input = s.pending_input(serial, &mut self.display);
        backend::draw(backends, (s, &self.poll), (false, false), input)?;
        s.schedule_diagnostics();
        s.flush_capture();
        s.flush_client_events(&mut self.display)?;
        s.settle_shm();

        Ok(())
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

impl Control for Fixture {
    fn windows(&self) -> Vec<WindowInfo> {
        query::windows(&self.state)
    }

    fn focused(&self) -> Option<u32> {
        query::focused(&self.state)
    }

    fn workspace(&self) -> usize {
        self.state.model.active_workspace()
    }

    fn animation(&self) -> AnimationState {
        query::animation(&self.state)
    }

    fn input(&mut self, event: Input) {
        let serial = self.state.serial;
        self.devices.deliver(&mut self.state, event);
        self.after_dispatch(serial).expect("draw after input");
    }

    fn frame(&mut self) -> Frame {
        frame::read(&mut self.state)
    }

    fn advance(&mut self, dt: Duration) {
        self.clock.advance(dt).expect("advance the virtual clock");
        self.settle().expect("serve compositor wakeups");

        // Twice: a configure can answer the first round trip.
        for _ in 0..2 {
            for index in 0..self.clients.len() {
                self.roundtrip(ClientId(index));
            }
        }
    }
}
