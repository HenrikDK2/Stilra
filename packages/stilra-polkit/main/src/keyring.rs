//! Secret Service prompter for gnome-keyring: unlock and new-keyring prompts use
//! Stilra's card instead of gcr's GTK dialog. Falls back to gcr when this process
//! is not running, because the bus name is then simply unowned or activatable.

mod caller;
mod exchange;
pub(crate) use exchange::network_exchange;
mod lifetime;
mod service;

use crate::network::{Choice, Dialog};
use service::{Answer, Job, NAME, PromptKind, Service};
use std::{collections::VecDeque, io, ops::ControlFlow, os::fd::AsFd};
use stilra_dbus::{Connection, Message, Ownership, own_name};
use stilra_sys::event::{Poll, SignalWatch, Timer};
use zeroize::Zeroizing;

const BUS: u64 = 1;
const SIGNAL: u64 = 2;
const PARENT: u64 = 3;
const RETRY: u64 = 4;

enum Outcome {
    Answered(Answer),
    Stopped,
}

struct Prompter<'a> {
    bus: Connection,
    name: stilra_dbus::OwnedName,
    service: Service,
    pending: VecDeque<Message>,
    poll: &'a Poll,
    signals: &'a mut SignalWatch,
    stop: bool,
}

impl Prompter<'_> {
    /// Return every stopped callback in this batch, including client departures.
    fn pump(&mut self) -> io::Result<Vec<service::Key>> {
        let mut stopped = Vec::new();

        while let Some(token) = self.poll.try_wait()? {
            self.requeue(token)?;
            if self.stop {
                return Ok(stopped);
            }
        }

        while let Some(message) = self.pending.pop_front() {
            match self.name.handle(&message) {
                Some(Ownership::Acquired) => stilra_log::info!("keyring", "prompter registered"),
                Some(_) => stilra_log::info!("keyring", "{NAME} owned elsewhere; waiting"),
                None => {}
            }

            let mut queued = std::mem::take(&mut self.pending);
            stopped.extend(self.service.handle(&mut self.bus, message, &mut queued)?);
            queued.append(&mut self.pending);
            self.pending = queued;
        }

        self.watch_bus()?;

        Ok(stopped)
    }

    fn present(&mut self, job: &Job) -> io::Result<Outcome> {
        let props = &job.props;

        let (title, labels): (&'static str, &[&str]) = match (job.kind, props.new_password) {
            (PromptKind::Confirm, _) => ("Confirm", &[]),
            (PromptKind::Password, true) => ("Create keyring", &["Password", "Confirm password"]),
            (PromptKind::Password, false) => ("Unlock keyring", &["Password"]),
        };

        let subtitle = [&props.message, &props.title]
            .into_iter()
            .find(|text| !text.is_empty())
            .cloned()
            .unwrap_or_default();
        let message = [&props.description, &props.warning]
            .into_iter()
            .filter(|text| !text.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let submit = if props.continue_label.is_empty() {
            "Unlock".into()
        } else {
            props.continue_label.clone()
        };
        let mut dialog = Dialog::plain(
            title,
            subtitle,
            (!message.is_empty()).then_some(message),
            labels,
            submit,
        );
        // Closing the card without a button (Escape) declines.
        let mut outcome = Outcome::Answered(Answer::Declined);
        let poll = self.poll;
        let mut failure = None;

        dialog.show("stilra-keyring-prompt", poll.as_fd(), |dialog| {
            let step = (|| {
                let stopped = self.pump()?;

                if self.stop || stopped.contains(&job.key) {
                    outcome = Outcome::Stopped;
                    return Ok(ControlFlow::Break(()));
                }

                match dialog.chosen() {
                    Some(Choice::Cancel) => {
                        outcome = Outcome::Answered(Answer::Declined);
                        return Ok(ControlFlow::Break(()));
                    }
                    Some(Choice::Submit) => {
                        let texts: Vec<&str> = dialog.values().map(|edit| edit.value()).collect();
                        let mismatch = texts
                            .get(1)
                            .is_some_and(|confirm| Some(confirm) != texts.first());
                        let secret = texts
                            .first()
                            .map(|text| Zeroizing::new(text.as_bytes().to_vec()));
                        drop(texts);

                        if mismatch {
                            dialog.reject("Passwords do not match");
                        } else {
                            outcome = Outcome::Answered(
                                secret.map_or(Answer::Confirmed, Answer::Password),
                            );
                            return Ok(ControlFlow::Break(()));
                        }
                    }
                    None => {}
                }

                io::Result::Ok(ControlFlow::Continue(dialog.take_dirty()))
            })();

            step.unwrap_or_else(|error| {
                failure = Some(error);
                ControlFlow::Break(())
            })
        })?;

        failure.map_or(Ok(outcome), Err)
    }

    fn run(&mut self) -> io::Result<()> {
        while !self.stop {
            self.pump()?;
            if self.stop {
                break;
            }

            if let Some(job) = self.service.jobs.pop_front() {
                match self.present(&job)? {
                    Outcome::Answered(answer) => {
                        self.service.answer(&mut self.bus, &job, answer)?
                    }
                    Outcome::Stopped if !self.stop => {}
                    Outcome::Stopped => {
                        self.service.answer(&mut self.bus, &job, Answer::Declined)?;
                    }
                }
            } else {
                self.poll.wait().and_then(|token| self.requeue(token))?;
            }
        }

        Ok(())
    }

    /// A woken `wait` consumed the token; feed it back through `pump`.
    fn requeue(&mut self, token: u64) -> io::Result<()> {
        match token {
            BUS => {
                self.bus.flush()?;
                self.pending.extend(self.bus.poll_read()?);
                self.watch_bus()?;
            }
            SIGNAL => {
                while self.signals.read()?.is_some() {}
                self.stop = true;
            }
            PARENT => self.stop = true,
            _ => {}
        }

        Ok(())
    }

    fn watch_bus(&self) -> io::Result<()> {
        self.poll
            .watch_service(self.bus.as_fd(), BUS, true, self.bus.wants_write(), false)
    }
}

pub fn run() -> io::Result<()> {
    stilra_sys::secret::disable_dumps()?;
    let mut signals = SignalWatch::shutdown_only()?;
    let poll = Poll::new()?;
    poll.watch(signals.as_fd(), SIGNAL)?;

    let watch_parent = std::env::args().any(|arg| arg == "--watch-parent");
    if watch_parent {
        poll.watch(std::io::stdin().as_fd(), PARENT)?;
    }

    // GetConnectionCredentials can return ProcessFD with the caller's pidfd.
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(io::Error::other)?;
    let mut delay = 0;
    while let Err(error) = serve(&address, &poll, &mut signals) {
        if signals.stop_requested() {
            return Ok(());
        }

        match error.kind() {
            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                if !watch_parent && delay == 0 =>
            {
                // There may be no session bus at all on a standalone launch.
                return Ok(());
            }
            io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::NotFound
            | io::ErrorKind::TimedOut => {}
            _ => return Err(error),
        }

        // No client, exchange or pending reply can cross a bus restart. Keep
        // logout responsive even if the session socket is missing for a while.
        let retry = Timer::registered(&poll, RETRY)?;
        delay = (delay * 2).clamp(100_000_000, 5_000_000_000);
        retry.set(delay)?;
        if poll.wait()? != RETRY {
            while signals.read()?.is_some() {}
            return Ok(());
        }
    }

    Ok(())
}

fn serve(address: &str, poll: &Poll, signals: &mut SignalWatch) -> io::Result<()> {
    let mut bus = Connection::connect_with_fds(address)?;
    // Queue behind a stray gcr-prompter instead of giving up; it exits when idle.
    let name = own_name(&mut bus, NAME, 0)?;
    Prompter {
        bus,
        name,
        service: Service::default(),
        pending: VecDeque::new(),
        poll,
        signals,
        stop: false,
    }
    .run()
}

/// Child that serves the prompter beside the network secret agent. It ends when
/// its stdin pipe closes, which also happens if the parent dies. Dropping the guard
/// closes the pipe and waits, so the prompter never outlives the agent that owns it.
pub fn spawn() -> Option<lifetime::Lifetime> {
    let exe = std::env::current_exe().ok()?;

    let mut command = std::process::Command::new(exe);
    stilra_sys::event::restore_signals_in_child(&mut command);

    command
        .args(["--keyring", "--watch-parent"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .inspect_err(|error| stilra_log::warn!("keyring", "prompter not started: {error}"))
        .ok()
        .map(lifetime::Lifetime::new)
}
