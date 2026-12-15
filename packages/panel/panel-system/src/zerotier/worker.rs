use std::{
    io,
    os::fd::AsFd,
    sync::{
        Arc,
        mpsc::{self, Receiver, SendError, Sender},
    },
    thread,
};

use stilra_sys::{
    event::{Poll, Timer},
    eventfd::EventFd,
    netlink::RouteMonitor,
};

use super::{
    Command, Health, Snapshot,
    clock::Moment,
    local::{Client, Local, Monitor},
    nicknames::Nicknames,
    rtnl,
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
        if let Some(wake) = &self.wake {
            let _ = wake.signal(1);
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
        if let Some(wake) = &self.wake {
            let _ = wake.signal(1);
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
            let units = Units::system(poll.clone(), BUS).ok();
            let links = RouteMonitor::subscribe().ok();
            let sources = Sources {
                wake,
                poll,
                timer,
                units,
                links,
            };
            let _ = run(publish, inbox, sources);
        })?;
    Ok(handle)
}

/// Everything the worker sleeps on.
struct Sources {
    wake: Arc<EventFd>,
    poll: Arc<Poll>,
    timer: Timer,
    units: Option<Units>,
    links: Option<RouteMonitor>,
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
        mut units,
        links,
    } = sources;
    let poll = &*poll;
    let mut session = Session::new(Local, Nicknames::load());
    if !publish(session.start()) {
        return Ok(());
    }
    let (mut watching, mut armed) = (false, None);
    let mut messages = Vec::new();
    loop {
        sync_links(
            poll,
            links.as_ref(),
            session.wants_links(),
            &mut watching,
            &mut messages,
        )?;
        let deadline = session.deadline();
        if deadline != armed {
            let wait = deadline.map_or(0, |at| {
                at.duration_since(Moment::now()).as_nanos().max(1) as u64
            });
            timer.set(wait)?;
            armed = deadline;
        }
        let step = match poll.wait()? {
            COMMANDS => {
                let _ = wake.read();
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
                if let Some(links) = &links {
                    messages.clear();
                    let lost = links.drain(&mut messages)?;
                    if lost || zerotier_event(&messages) {
                        session.event(Moment::now());
                    }
                }
                Step::Continue
            }
            BUS => {
                let mut step = Step::Continue;
                if let Some(units) = &mut units {
                    for state in units.ready()? {
                        if let Step::Quit = session.unit(&state, Moment::now(), &mut publish) {
                            step = Step::Quit;
                        }
                    }
                }
                step
            }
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

/// Watch interface events only while the popup is open. Closed, the socket is
/// removed from epoll, so link churn costs no wakeups; it is drained and
/// ignored on the way back in, because opening reads everything afresh.
fn sync_links(
    poll: &Poll,
    links: Option<&RouteMonitor>,
    wanted: bool,
    watching: &mut bool,
    scratch: &mut Vec<u8>,
) -> io::Result<()> {
    let Some(links) = links else {
        return Ok(());
    };
    if wanted == *watching {
        return Ok(());
    }
    if wanted {
        scratch.clear();
        links.drain(scratch)?;
        scratch.clear();
        poll.watch(links.as_fd(), LINKS)?;
    } else {
        poll.unwatch(links.as_fd())?;
    }
    *watching = wanted;
    Ok(())
}

/// Whether any message concerns a ZeroTier interface (`zt…`).
fn zerotier_event(messages: &[u8]) -> bool {
    rtnl::link_events(messages)
        .iter()
        .any(|event| match &event.name {
            Some(name) => name.starts_with("zt"),
            None => zerotier_index(event.index),
        })
}

/// Address messages carry an index only; map it through sysfs.
fn zerotier_index(index: u32) -> bool {
    std::fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("zt"))
        .any(|entry| {
            std::fs::read_to_string(entry.path().join("ifindex"))
                .is_ok_and(|text| text.trim().parse() == Ok(index))
        })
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
                        self.stopped = (!start).then_some(unit);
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

#[cfg(test)]
mod tests;
