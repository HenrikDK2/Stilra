use std::{io, os::fd::AsFd, sync::Arc};

use stilra_sys::event::{Poll, Timer};

use crate::{
    BusSource, Connection, DO_NOT_QUEUE, Kind, Message, ObjectServer, OwnedName, Ownership, Value,
    own_name,
};

const STARTUP_TIMEOUT_NS: u64 = 2_000_000_000;

/// Outcome of claiming a desktop service.
/// See [`SessionInstance`] for a launch that handles each outcome.
pub enum SessionLaunch {
    Primary(Box<SessionInstance>),
    Forwarded,
    NoSessionBus,
}

/// A named, poll-driven desktop service with single-instance launch forwarding.
///
/// ```no_run
/// # use std::sync::Arc;
/// # use stilra_dbus::{Message, ObjectServer, SessionInstance, SessionLaunch};
/// # use stilra_sys::event::Poll;
/// # fn launch(objects: ObjectServer, open: impl Fn() -> Message) -> std::io::Result<()> {
/// let poll = Arc::new(Poll::new()?);
/// let startup = SessionInstance::start(
///     &poll, 0, 1, "org.example.Notes", || Ok(objects), Some(open),
/// )?;
/// let mut primary = match startup {
///     SessionLaunch::Primary(service) => service,
///     SessionLaunch::Forwarded | SessionLaunch::NoSessionBus => return Ok(()),
/// };
/// while poll.wait()? == 0 {
///     primary.dispatch()?;
/// }
/// # Ok(())
/// # }
/// ```
pub struct SessionInstance {
    source: BusSource,
    name: OwnedName,
    objects: ObjectServer,
}

impl SessionInstance {
    /// Claim a name without queueing. With a launch call, use the session bus and
    /// forward the call if an owner exists. Without one, use the activating bus.
    ///
    /// Reserve distinct tokens for the connection and startup deadline. Register
    /// unrelated sources after startup, since this method consumes poll events.
    pub fn start(
        poll: &Arc<Poll>,
        bus_token: u64,
        deadline_token: u64,
        name: &str,
        objects: impl FnOnce() -> io::Result<ObjectServer>,
        forward: Option<impl Fn() -> Message>,
    ) -> io::Result<SessionLaunch> {
        let mut connection = if forward.is_some() {
            match Connection::session() {
                Ok(connection) => connection,
                Err(_) => return Ok(SessionLaunch::NoSessionBus),
            }
        } else {
            Connection::session_activation()?
        };

        let ownership = own_name(&mut connection, name, DO_NOT_QUEUE)?;
        let source = BusSource::new(connection, poll.clone(), bus_token)?;
        let mut service = Self {
            source,
            name: ownership,
            objects: objects()?,
        };

        let timer = Timer::new()?;
        poll.watch(timer.as_fd(), deadline_token)?;
        timer.set(STARTUP_TIMEOUT_NS)?;
        let mut forwarding = None;

        while poll.wait()? == bus_token {
            let mut outcome = None;
            let mut reply = None;
            service.dispatch_with(|ownership, message| {
                outcome = ownership.or(outcome.take());

                if forwarding.is_some()
                    && matches!(message.kind, Kind::Return | Kind::Error)
                    && message.reply_serial == forwarding
                {
                    reply = Some(forward_result(message, service_label(name)));
                }
            })?;

            if let Some(result) = reply {
                result?;
                return Ok(SessionLaunch::Forwarded);
            }

            match outcome {
                Some(Ownership::Acquired) => return Ok(SessionLaunch::Primary(Box::new(service))),
                Some(Ownership::Denied) => {
                    let Some(forward) = &forward else {
                        return Ok(SessionLaunch::Forwarded);
                    };

                    forwarding = Some(service.source.send(forward())?);
                }
                Some(Ownership::Lost) => return Err(service.name_lost()),
                None => {}
            }
        }

        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("{} startup timed out", service_label(name)),
        ))
    }

    pub fn dispatch(&mut self) -> io::Result<()> {
        let mut lost = false;
        self.dispatch_with(|ownership, _| lost |= ownership == Some(Ownership::Lost))?;

        if lost {
            return Err(self.name_lost());
        }

        Ok(())
    }

    fn name_lost(&self) -> io::Error {
        io::Error::other(format!("{} name lost", service_label(self.name.name())))
    }

    fn dispatch_with(
        &mut self,
        mut observe: impl FnMut(Option<Ownership>, &Message),
    ) -> io::Result<()> {
        self.source.dispatch(|connection, message| {
            observe(self.name.handle(&message), &message);

            if self.name.owned() {
                for reply in self.objects.dispatch(&message) {
                    connection.send(reply)?;
                }
            }

            Ok(())
        })
    }
}

fn service_label(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn forward_result(reply: &Message, label: &str) -> io::Result<()> {
    if reply.kind == Kind::Return {
        return Ok(());
    }

    let error = match reply.body.as_slice() {
        [Value::String(message)] => message.clone(),
        _ => reply
            .error_name
            .clone()
            .unwrap_or_else(|| format!("{label} call failed")),
    };

    Err(io::Error::other(error))
}
