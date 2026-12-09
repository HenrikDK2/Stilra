//! Secret Service prompter for gnome-keyring: unlock and new-keyring prompts use
//! Stilra's card instead of gcr's GTK dialog. Falls back to gcr when this process
//! is not running, because the bus name is then simply unowned or activatable.

mod caller;
mod exchange;
mod lifetime;
mod service;

use crate::network::{Choice, Dialog};
use service::{Answer, Job, Kind2, NAME, Service};
use std::{collections::VecDeque, io, ops::ControlFlow, os::fd::AsFd, rc::Rc};
use stilra_dbus::{Connection, Message, Ownership, own_name};
use stilra_sys::event::{Poll, SignalWatch};
use zeroize::Zeroizing;

const BUS: u64 = 1;
const SIGNAL: u64 = 2;
const PARENT: u64 = 3;
const OWNER_CHANGES: &str = "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged'";

enum Outcome {
    Answered(Answer),
    Stopped,
}

struct Prompter {
    bus: Connection,
    name: stilra_dbus::OwnedName,
    service: Service,
    pending: VecDeque<Message>,
    poll: Rc<Poll>,
    signals: SignalWatch,
    stop: bool,
}

impl Prompter {
    /// Read bus traffic and signals that are ready. Returns the callback whose
    /// prompt was stopped by its client, if any.
    fn pump(&mut self) -> io::Result<Option<service::Key>> {
        let mut stopped = None;

        while let Some(token) = self.poll.try_wait()? {
            match token {
                BUS => {
                    self.bus.flush()?;
                    self.pending.extend(self.bus.poll_read()?);
                }
                SIGNAL => {
                    while self.signals.read()?.is_some() {}
                    self.stop = true;
                }
                PARENT => self.stop = true,
                _ => {}
            }
        }

        while let Some(message) = self.pending.pop_front() {
            match self.name.handle(&message) {
                Some(Ownership::Acquired) => stilra_log::info!("keyring", "prompter registered"),
                Some(_) => stilra_log::info!("keyring", "{NAME} owned elsewhere; waiting"),
                None => {}
            }

            let mut queued = std::mem::take(&mut self.pending);
            let key = self.service.handle(&mut self.bus, message, &mut queued)?;
            queued.append(&mut self.pending);
            self.pending = queued;
            stopped = stopped.or(key);
        }

        self.poll
            .watch_service(self.bus.as_fd(), BUS, true, self.bus.wants_write(), false)?;

        Ok(stopped)
    }

    fn present(&mut self, job: &Job) -> io::Result<Outcome> {
        let props = &job.props;

        let (title, labels): (&'static str, &[&str]) = match (job.kind, props.new_password) {
            (Kind2::Confirm, _) => ("Confirm", &[]),
            (Kind2::Password, true) => ("Create keyring", &["Password", "Confirm password"]),
            (Kind2::Password, false) => ("Unlock keyring", &["Password"]),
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
        let poll = self.poll.clone();

        dialog.show("stilra-keyring-prompt", poll.as_fd(), |dialog| {
            let step = (|| {
                let stopped = self.pump()?;

                if self.stop || stopped.as_ref() == Some(&job.key) {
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
                stilra_log::warn!("keyring", "prompt aborted: {error}");
                self.stop = true;
                ControlFlow::Break(())
            })
        })?;

        Ok(outcome)
    }

    fn run(&mut self) -> io::Result<()> {
        while !self.stop {
            self.pump()?;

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
            } else if self.service.jobs.is_empty() {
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
}

pub fn run() -> io::Result<()> {
    stilra_sys::secret::disable_dumps()?;
    let signals = SignalWatch::shutdown_only()?;

    let mut bus = match Connection::session() {
        Ok(bus) => bus,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(());
        }

        Err(error) => return Err(error),
    };

    // Queue behind a stray gcr-prompter instead of giving up; it exits when idle.
    let name = own_name(&mut bus, NAME, 0)?;
    bus.add_match(OWNER_CHANGES)?;
    let poll = Rc::new(Poll::new()?);
    poll.watch(signals.as_fd(), SIGNAL)?;

    if std::env::args().any(|arg| arg == "--watch-parent") {
        poll.watch(std::io::stdin().as_fd(), PARENT)?;
    }

    let mut prompter = Prompter {
        bus,
        name,
        service: Service::default(),
        pending: VecDeque::new(),
        poll,
        signals,
        stop: false,
    };

    prompter.run()
}

/// Child that serves the prompter beside the network secret agent. It ends when
/// its stdin pipe closes, which also happens if the parent dies. Dropping the guard
/// closes the pipe and waits, so the prompter never outlives the agent that owns it.
pub fn spawn() -> Option<lifetime::Lifetime> {
    let exe = std::env::current_exe().ok()?;

    std::process::Command::new(exe)
        .args(["--keyring", "--watch-parent"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .inspect_err(|error| stilra_log::warn!("keyring", "prompter not started: {error}"))
        .ok()
        .map(lifetime::Lifetime::new)
}
