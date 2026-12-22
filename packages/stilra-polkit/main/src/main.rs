//! PolicyKit authentication helper: challenges, NetworkManager secrets and SSH askpass.
mod authority_loss;
mod dialog;
mod keyring;
mod network;
mod view;

use dialog::{Dialog, Outcome};
use std::{collections::VecDeque, io, ops::ControlFlow, os::fd::AsFd, rc::Rc};
use stilra_app::overlay::{ActiveField, MenuExit, Overlay};
use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_polkit_agent::{
    AGENT, CANCELLED, FAILED, PATH,
    authority::Challenge,
    registration::{Ending, Registration},
};

use stilra_sys::event::{Poll, SignalEvent, SignalWatch, Timer};
const BUS: u64 = 1;
const SIGNAL: u64 = 2;
const HELPER: u64 = 3;
const PARENT: u64 = 4;
const RETRY: u64 = 5;
const RETRY_NS: u64 = 1_000_000_000;
/// Why the callbacks of a running dialog find one.
const ACTIVE: &str = "a dialog runs until its request is taken back";

struct Request {
    call: Message,
    challenge: Challenge,
}

struct Agent {
    bus: Connection,
    registration: Registration,
    poll: Rc<Poll>,
    signals: SignalWatch,
    queue: VecDeque<Request>,
    active: Option<Dialog>,
    stop: bool,
    /// The authority owner is gone: requests were dropped and a new owner is awaited.
    lost: bool,
    retry: Timer,
}

impl Agent {
    fn dispatch(&mut self, mut call: Message) -> io::Result<()> {
        match self.registration.ending(&call) {
            Some(Ending::Session) => {
                self.stop = true;
                return Ok(());
            }
            Some(Ending::Authority) => {
                self.lose_authority();
                return Ok(());
            }
            None => {}
        }

        if call.kind != Kind::Call {
            return Ok(());
        }

        if call.sender.as_deref() != Some(&self.registration.owner)
            || call.path.as_deref() != Some(PATH)
            || call.interface.as_deref() != Some(AGENT)
        {
            self.bus
                .send(call.error("org.freedesktop.DBus.Error.AccessDenied", "Access denied"))?;
            return Ok(());
        }

        match (call.member.as_deref(), call.body.as_slice()) {
            (Some("BeginAuthentication"), body) => {
                if let Some(challenge) = Challenge::parse(body) {
                    call.body.clear();
                    self.queue.push_back(Request { call, challenge });
                } else {
                    self.bus
                        .send(call.error(FAILED, "Unsupported authentication request"))?;
                }
            }
            (Some("CancelAuthentication"), [Value::String(cookie)]) => {
                if let Some(active) = &mut self.active
                    && active.request.challenge.cookie == *cookie
                {
                    active.finish(Outcome::Cancelled);
                } else if let Some(index) = self
                    .queue
                    .iter()
                    .position(|r| r.challenge.cookie == *cookie)
                    && let Some(request) = self.queue.remove(index)
                {
                    self.bus.send(request.call.error(CANCELLED, "Cancelled"))?;
                }

                self.bus.send(call.reply(vec![]))?;
            }
            _ => {
                self.bus.send(
                    call.error("org.freedesktop.DBus.Error.UnknownMethod", "Unknown method"),
                )?;
            }
        }

        Ok(())
    }

    fn events(&mut self, token: u64) -> io::Result<()> {
        match token {
            BUS => {
                self.bus.flush()?;

                for msg in self.bus.poll_read()? {
                    self.dispatch(msg)?;
                }
            }
            SIGNAL => {
                while let Some(signal) = self.signals.read()? {
                    if signal == SignalEvent::Stop {
                        self.stop = true;
                    }
                }
            }
            HELPER => {
                if let Some(dialog) = &mut self.active {
                    dialog.ready(&self.signals, &self.poll);
                }
            }
            PARENT => self.stop = true,
            RETRY => {
                self.retry.consume()?;

                if self.lost {
                    self.reregister()?;
                }
            }
            _ => {}
        }

        self.poll
            .watch_service(self.bus.as_fd(), BUS, true, self.bus.wants_write(), false)
    }

    fn run(&mut self) -> io::Result<()> {
        while let Some(msg) = self.registration.pending.pop_front() {
            self.dispatch(msg)?;
        }

        self.events(BUS)?;

        while !self.stop {
            if let Some(request) = self.queue.pop_front() {
                let mut dialog = Dialog::new(request);
                dialog.start(&self.signals, &self.poll);
                let size = view::size(&dialog);
                self.active = Some(dialog);
                let poll = self.poll.clone();
                let hitboxes = std::cell::Cell::new(view::Layout::default());
                let result = Overlay::dialog("stilra-polkit", size)
                    .wake_on(poll.as_fd())
                    .animation_frames()
                    .run_edit_timed(
                        self,
                        |size| size,
                        (
                            |agent: &mut Agent, event, _| {
                                let dialog = agent.active.as_mut().expect(ACTIVE);

                                if dialog.outcome == Outcome::Open {
                                    dialog.input(
                                        event,
                                        &hitboxes.get(),
                                        &agent.signals,
                                        &agent.poll,
                                    );
                                }
                            },
                            |agent: &Agent, _, x, y| {
                                agent
                                    .active
                                    .as_ref()
                                    .expect(ACTIVE)
                                    .hit(&hitboxes.get(), x, y)
                            },
                        ),
                        |agent, _| agent.update(),
                        (
                            |agent, brush, size, focused, pointer| {
                                let dialog = agent.active.as_ref().expect(ACTIVE);
                                hitboxes.set(view::paint(dialog, brush, *size, focused, pointer));
                            },
                            |agent, _| {
                                let dialog = agent.active.as_mut()?;
                                let (_, echo) = dialog.prompt.as_ref()?;
                                dialog.picker.is_none().then_some(
                                    ActiveField::new(&mut dialog.answer)
                                        .editing(dialog.focus == 2)
                                        .allow_export(*echo),
                                )
                            },
                        ),
                    );
                let dialog = self.active.take().expect(ACTIVE);

                if dialog.outcome == Outcome::Failed || result.is_err() {
                    stilra_log::warn!(
                        "action",
                        operation = "authenticate",
                        action = dialog.request.challenge.action,
                        error = result.as_ref().err(),
                        "authorization failed"
                    );
                }

                let reply = match dialog.outcome {
                    Outcome::Success => dialog.request.call.reply(vec![]),
                    Outcome::Failed => dialog.request.call.error(FAILED, "Authentication failed"),
                    _ if result.is_err() => dialog.request.call.error(FAILED, "Dialog unavailable"),
                    _ => dialog.request.call.error(CANCELLED, "Cancelled"),
                };

                self.bus.send(reply)?;
                self.events(BUS)?;
            } else {
                self.events(self.poll.wait()?)?;
            }
        }

        Ok(())
    }

    fn update(&mut self) -> ControlFlow<MenuExit, (bool, Option<u64>)> {
        loop {
            match self.poll.try_wait() {
                Ok(Some(token)) if self.events(token).is_ok() && !self.stop => {}
                Ok(None) => break,
                _ => {
                    self.stop = true;
                    break;
                }
            }
        }

        let dialog = self.active.as_mut().expect(ACTIVE);

        if self.stop || dialog.outcome != Outcome::Open {
            ControlFlow::Break(MenuExit::Dismiss)
        } else {
            ControlFlow::Continue(dialog.frame(stilra_wlclient::monotonic_ns()))
        }
    }
}

fn run() -> io::Result<()> {
    stilra_sys::secret::disable_dumps()?;
    let signals = SignalWatch::new()?;
    let Some((bus, registration)) = Registration::connect().inspect_err(|error| {
        stilra_log::error!("polkit", "registration failed: {error}");
    })?
    else {
        stilra_log::info!("polkit", "authentication agent unavailable");
        return Ok(());
    };
    stilra_log::info!("polkit", "authentication agent registered");

    let poll = Rc::new(Poll::new()?);
    poll.watch(signals.as_fd(), SIGNAL)?;
    let retry = Timer::registered(&poll, RETRY)?;

    if std::env::args().nth(1).as_deref() == Some("--watch-parent") {
        poll.watch(std::io::stdin().as_fd(), PARENT)?;
    }

    let mut agent = Agent {
        bus,
        registration,
        poll,
        signals,
        queue: VecDeque::new(),
        active: None,
        stop: false,
        lost: false,
        retry,
    };

    let result = agent.run();
    agent.active.take();

    for request in agent.queue.drain(..) {
        let _ = agent
            .bus
            .send(request.call.error(CANCELLED, "Session ended"));
    }

    let closed = if agent.lost {
        Ok(())
    } else {
        agent.registration.close(&mut agent.bus)
    };

    result.and(closed)
}

fn main() -> std::process::ExitCode {
    let _logs = stilra_log::init("stilra-polkit");
    let network = std::env::args().any(|arg| arg == "--network");
    let keyring = std::env::args().any(|arg| arg == "--keyring");

    let result = if keyring {
        keyring::run()
    } else if network {
        network::run()
    } else {
        run()
    };

    if let Err(error) = result {
        stilra_log::fatal(format_args!("stilra-polkit: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
