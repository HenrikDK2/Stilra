#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use std::{
    io,
    os::fd::AsFd,
    sync::{
        Arc,
        mpsc::{self, Receiver, SendError, Sender},
    },
    thread,
    time::Duration,
};

use stilra_sys::{
    event::{Poll, Timer},
    eventfd::EventFd,
};
use stilra_sys_net::netlink::RouteMonitor;

use sources::{bus_ready, links_ready, sync_links};

use super::{
    Command, Health, Snapshot,
    clock::Moment,
    local::{Client, Local, Monitor},
    nicknames::Nicknames,
    revive::Revive,
    session::{Session, Step},
    units::Units,
    valid_id,
};

const COMMANDS: u64 = 0;
const LINKS: u64 = 1;
const BUS: u64 = 2;
const TIMER: u64 = 3;

/// Sends commands to the worker and wakes it, since it sleeps with no timer.
pub struct Handle {
    inbox: Option<Sender<Command>>,
    wake: Option<Arc<EventFd>>,
}

impl Handle {
    pub fn send(&self, command: Command) -> Result<(), SendError<Command>> {
        let inbox = self.inbox.as_ref().ok_or(SendError(command.clone()))?;
        inbox.send(command)?;
        if let Some(wake) = &self.wake
            && let Err(error) = wake.signal(1)
        {
            stilra_log::warn!("zerotier", "eventfd signal failed: {error}");
        }
        Ok(())
    }

    /// A handle whose commands only queue, for tests that read the channel.
    pub fn detached(inbox: Sender<Command>) -> Self {
        Self {
            inbox: Some(inbox),
            wake: None,
        }
    }
}

impl Drop for Handle {
    /// Close the channel, then wake the worker so it sees the hang-up and ends.
    fn drop(&mut self) {
        self.inbox = None;
        if let Some(wake) = &self.wake
            && let Err(error) = wake.signal(1)
        {
            stilra_log::warn!("zerotier", "eventfd shutdown signal failed: {error}");
        }
    }
}

/// Serialize actions and events away from the Wayland thread. A closed
/// mailbox (publish returns false) or dropping every handle ends the worker.
///
/// The thread blocks in epoll with no timeout. It wakes for a command, for
/// ZeroTier's systemd unit changing, for interface changes (watched only while
/// the popup is open) and for one timer that is armed only while the user is
/// on a network's member list or a refresh is settling.
pub fn watch(publish: impl FnMut(Snapshot) -> bool + Send + 'static) -> io::Result<Handle> {
    let openers = Openers {
        units: Box::new(|poll| Units::system(poll, BUS)),
        links: Box::new(RouteMonitor::subscribe),
        first_retry: super::revive::FIRST,
    };
    spawn(publish, openers)
}

fn spawn(
    publish: impl FnMut(Snapshot) -> bool + Send + 'static,
    openers: Openers,
) -> io::Result<Handle> {
    let (sender, inbox) = mpsc::channel();
    let wake = Arc::new(EventFd::new(0, false)?);
    let poll = Arc::new(Poll::new()?);
    poll.watch(wake.as_fd(), COMMANDS)?;
    let timer = Timer::registered(&poll, TIMER)?;
    let handle = Handle {
        inbox: Some(sender),
        wake: Some(wake.clone()),
    };
    thread::Builder::new()
        .name("panel-zerotier".into())
        .spawn(move || {
            let sources = Sources {
                wake,
                poll,
                timer,
                openers,
            };
            if let Err(error) = run(publish, inbox, sources) {
                stilra_log::warn!("zerotier", "worker stopped: {error}");
            }
        })?;
    Ok(handle)
}

/// How the worker builds the event sources it can lose and rebuild.
struct Openers {
    units: Box<dyn Fn(Arc<Poll>) -> io::Result<Units> + Send>,
    links: Box<dyn Fn() -> io::Result<RouteMonitor> + Send>,
    first_retry: Duration,
}

/// Everything the worker sleeps on.
struct Sources {
    wake: Arc<EventFd>,
    poll: Arc<Poll>,
    timer: Timer,
    openers: Openers,
}

fn run(
    mut publish: impl FnMut(Snapshot) -> bool,
    inbox: Receiver<Command>,
    sources: Sources,
) -> io::Result<()> {
    let Sources {
        wake,
        poll,
        mut timer,
        openers,
    } = sources;
    let open_units = || (openers.units)(poll.clone());
    let mut units = Revive::open("system bus", openers.first_retry, Moment::now(), open_units);
    let mut links = Revive::open(
        "interface events",
        openers.first_retry,
        Moment::now(),
        &openers.links,
    );
    let poll = &*poll;
    let mut session = Session::new(Local, Nicknames::load());
    if !publish(session.start()) {
        return Ok(());
    }
    let (mut watching, mut armed) = (false, None);
    let mut messages = Vec::new();
    loop {
        let now = Moment::now();
        units.revive(now, open_units);
        let wants_links = session.wants_links();
        if wants_links && links.revive(now, &openers.links) {
            watching = false;
        }
        sync_links(poll, &mut links, wants_links, &mut watching, &mut messages);
        // A broken source is rebuilt on a backoff; a healthy worker arms nothing.
        let deadline = [
            session.deadline(),
            units.deadline(),
            links.deadline().filter(|_| wants_links),
        ]
        .into_iter()
        .flatten()
        .min();
        if deadline != armed {
            let wait = deadline.map_or(0, |at| {
                at.duration_since(Moment::now()).as_nanos().max(1) as u64
            });
            timer.set(wait)?;
            armed = deadline;
        }
        let step = match poll.wait()? {
            COMMANDS => {
                if let Err(error) = wake.read()
                    && error.kind() != io::ErrorKind::WouldBlock
                {
                    stilra_log::warn!("zerotier", "eventfd wake read failed: {error}");
                }
                let mut step = Step::Continue;
                loop {
                    match inbox.try_recv() {
                        Ok(command) => {
                            if let Step::Quit =
                                session.command(command, Moment::now(), &mut publish)
                            {
                                step = Step::Quit;
                                break;
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                    }
                }
                step
            }
            LINKS => {
                if links_ready(&mut links, &mut session, &mut messages) {
                    watching = false;
                }
                Step::Continue
            }
            BUS => bus_ready(&mut units, &mut session, &mut publish),
            _ => {
                timer.consume()?;
                armed = None;
                session.due(Moment::now(), &mut publish)
            }
        };
        if let Step::Quit = step {
            return Ok(());
        }
    }
}

impl Monitor {
    pub(super) fn execute(
        &mut self,
        client: &mut impl Client,
        current: &Snapshot,
        command: Command,
        publish: &mut impl FnMut(Snapshot) -> bool,
    ) -> Option<Snapshot> {
        let error = match &command {
            Command::Refresh | Command::Nickname(..) | Command::Watch(_) | Command::Probing(_) => {
                None
            }
            Command::Join(id) => {
                if !valid_id(id) {
                    Some("Enter all 16 hexadecimal digits.")
                } else if current.read_only
                    || !matches!(current.health, Health::Online | Health::Offline)
                {
                    Some("Check local ZeroTier access.")
                } else if client.run("zerotier-cli", &["join", id]).is_none() {
                    Some("Couldn’t join. Check ZeroTier access.")
                } else {
                    None
                }
            }
            Command::Start | Command::Stop => {
                let start = command == Command::Start;
                if let Some(unit) = self.unit {
                    let transition = if start {
                        Health::Starting
                    } else {
                        Health::Stopping
                    };
                    if !publish(Snapshot {
                        visible: true,
                        health: transition,
                        ..Snapshot::default()
                    }) {
                        return None;
                    }
                    let action = if start { "start" } else { "stop" };
                    if client
                        .run("systemctl", &["--system", "--no-pager", action, unit])
                        .is_some()
                    {
                        None
                    } else if start {
                        Some("Couldn’t start. Check permissions.")
                    } else {
                        Some("Couldn’t stop. Check permissions.")
                    }
                } else {
                    Some("ZeroTier is unavailable.")
                }
            }
        };
        let mut next = self.read(client);
        if let Some(error) = error {
            next.error = Some(error.into());
        }
        next.reply = Some(command);
        Some(next)
    }
}

mod sources;
#[cfg(test)]
mod tests;
