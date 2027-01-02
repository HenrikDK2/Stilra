//! The in-process [`Control`]: compositor `State`, display, clients and the loop that
//! serves them. Bounded waits serve due timers and outstanding copies and draws.

use super::{
    AnimationState, Client, Control, Frame, Input, Options, WindowInfo, boot, clock, frame, hdr,
    input, query,
};
use std::io;
use std::rc::Rc;
use std::time::Duration;
use stilra_sys::event::Poll;
use wayland_server::Display;
use wm::internals::commit::dmabuf::fence::acquire::DmabufFenceAcquireStateOps as _;
use wm::internals::commit::timing::TimingStateOps as _;
use wm::internals::diagnostics::mapping::MappingState as _;
use wm::internals::input::input_devices::source::DeviceSourceState as _;
use wm::internals::window_management::overview::OverviewControlState as _;
use wm_capture_ops::flush::FlushCaptures as _;
use wm_commit_shm::shm_warm::ShmWarmStateOps as _;
use wm_dnd::dnd::DndState as _;
use wm_lifecycle::cleanup::LifecycleCleanupState as _;
use wm_lifecycle::pass::PassState as _;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_state::State;

/// Wakeups served in one settle before the fixture calls the loop stuck.
const SETTLE_LIMIT: usize = 10_000;
/// One blocking wait for a kernel notification, in milliseconds.
const DUE_WAIT_MS: i32 = 1;
/// Waits in one settle before a pending notification is considered lost.
const DUE_WAIT_LIMIT: usize = 2_000;

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Index of a client in the fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientId(pub usize);

pub struct Fixture {
    pub(super) state: State,
    pub(super) display: Display<State>,
    pub(super) poll: Rc<Poll>,
    pub(super) headless: wm_backend_loop::headless::Events,
    pub(super) clock: clock::Clock,
    pub(super) devices: input::Devices,
    pub(super) refresh: u32,
    pub(super) clients: Vec<Client>,
    pub(super) hdr: hdr::Hooks,
    pub(super) xserver: Option<wm_xwayland::Server>,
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
        let origin = wm_capture::policy::Origin::new(&server, &self.state.consent.policy);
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

    /// Serves wakeups until due timers, SHM copies, issue reports and submitted GPU draws finish.
    fn settle(&mut self) -> Result<()> {
        let mut due_waits = 0;

        for _ in 0..SETTLE_LIMIT {
            let token = match self.poll.try_wait()? {
                Some(token) => token,
                None => {
                    // New damage waits behind a submitted draw. Process its fence before
                    // advancing time or reading back what could still be the old image.
                    let pending = if self.clock.timers_due()? {
                        "due timer"
                    } else if self.state.shm.copies.any_in_flight() {
                        "SHM copy"
                    } else if self.state.diagnostics.issue.in_flight() {
                        "issue report"
                    } else if self.state.gpu_busy() {
                        "GPU frame fence"
                    } else {
                        return Ok(());
                    };

                    due_waits += 1;

                    if due_waits > DUE_WAIT_LIMIT {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("waiting for {pending}"),
                        )
                        .into());
                    }

                    match self.poll.wait_timeout(DUE_WAIT_MS)? {
                        Some(token) => token,
                        None => continue,
                    }
                }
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
        if wm::internals::run::wake::owned(token) {
            wm::internals::run::wake::serve(&mut self.state, token, &self.poll, self.refresh)?;
        } else if !super::xwayland::serve(self, token)? {
            let s = &mut self.state;

            match token {
                5 => self.headless.tick(s, self.refresh)?,
                token if hdr::Hooks::owns(token) => self.hdr.fired()?,
                2 => {
                    s.dispatch_clients(&mut self.display)?;
                    s.update_dnd(0);
                }
                token if wm::internals::input_devices::source::owns(token) => {
                    s.read_fake_input(token)?
                }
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
        wm::internals::backend::draw(backends, (s, &self.poll), false, input)?;
        s.settle_overview_pointer();
        s.schedule_diagnostics();
        s.flush_capture();
        s.flush_client_events(&mut self.display)?;
        s.settle_shm();
        s.settle_fence_timer();
        s.watch_overdue_frames()?;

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
