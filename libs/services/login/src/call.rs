use crate::{AUTO_SESSION, MANAGER, MANAGER_PATH, SERVICE, SESSION};
use std::{io, os::fd::AsFd, time::Duration};
use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::event::{Poll, Timer};

/// System transition requested through logind.
///
/// ```
/// let request = stilra_login::RequestKind::Power {
///     action: stilra_login::PowerAction::Suspend,
///     interactive: false,
/// };
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PowerAction {
    Suspend,
    Reboot,
    PowerOff,
}

/// An action directed to logind or this process's session.
///
/// ```no_run
/// stilra_login::RequestKind::Lock.run()?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub enum RequestKind<'a> {
    Power {
        action: PowerAction,
        interactive: bool,
    },
    Lock,
    Brightness {
        device: &'a str,
        raw: u32,
    },
}

impl PowerAction {
    /// Check whether an unprivileged client can suspend without interaction.
    pub fn can_suspend() -> io::Result<bool> {
        let query =
            stilra_dbus::Proxy::new(MANAGER_PATH, MANAGER).call(SERVICE, "CanSuspend", vec![]);
        let reply = RequestKind::run_message(query)?;

        Ok(matches!(reply.body.first(), Some(Value::String(answer)) if answer == "yes"))
    }
}

impl RequestKind<'_> {
    /// Send on a caller-owned bus. Check the returned request on bus readiness.
    pub fn send(self, bus: &mut Connection) -> io::Result<Request> {
        Ok(Request {
            serial: bus.send(self.message())?,
        })
    }

    /// Send a one-shot command and watch the private bus on the supplied poll.
    pub fn connect(self, poll: &Poll, token: u64) -> io::Result<PendingRequest> {
        let mut bus = Connection::system()?;
        let request = self.send(&mut bus)?;
        poll.watch_service(bus.as_fd(), token, true, bus.wants_write(), false)?;

        Ok(PendingRequest {
            bus,
            request,
            token,
        })
    }

    /// Issue a one-shot request and wait for its reply on a private connection.
    pub fn run(self) -> io::Result<()> {
        Self::run_message(self.message()).map(|_| ())
    }

    /// Issue a one-shot request on a background thread.
    pub fn spawn(self, completed: impl FnOnce(io::Result<()>) + Send + 'static) {
        let message = self.message();
        std::thread::spawn(move || completed(Self::run_message(message).map(|_| ())));
    }

    fn message(self) -> Message {
        match self {
            Self::Power {
                action,
                interactive,
            } => stilra_dbus::Proxy::new(MANAGER_PATH, MANAGER).call(
                SERVICE,
                match action {
                    PowerAction::Suspend => "Suspend",
                    PowerAction::Reboot => "Reboot",
                    PowerAction::PowerOff => "PowerOff",
                },
                vec![Value::Bool(interactive)],
            ),
            Self::Lock => {
                stilra_dbus::Proxy::new(AUTO_SESSION, SESSION).call(SERVICE, "Lock", vec![])
            }
            Self::Brightness { device, raw } => brightness(SERVICE, AUTO_SESSION, device, raw),
        }
    }

    fn run_message(message: Message) -> io::Result<Message> {
        const BUS: u64 = 1;
        const TIMEOUT: u64 = 2;
        const WAIT: Duration = Duration::from_secs(5);

        let mut bus = Connection::system()?;
        let poll = Poll::new()?;
        let timeout = Timer::new()?;
        timeout.set(WAIT.as_nanos() as u64 / u64::from(stilra_os_api::time::scale()))?;
        poll.watch(timeout.as_fd(), TIMEOUT)?;
        let request = Request {
            serial: bus.send(message)?,
        };

        loop {
            poll.watch_service(bus.as_fd(), BUS, true, bus.wants_write(), false)?;

            if poll.wait()? == TIMEOUT {
                return Err(io::ErrorKind::TimedOut.into());
            }

            if let Some(reply) = request.read_reply(&mut bus)? {
                return match reply.kind {
                    Kind::Error => Err(io::Error::other(error_text(&reply))),
                    _ => Ok(reply),
                };
            }
        }
    }
}

/// A pending reply to one of this client's requests.
///
/// ```no_run
/// # fn ready(bus: &mut stilra_dbus::Connection) -> std::io::Result<()> {
/// let request = stilra_login::RequestKind::Lock.send(bus)?;
/// // Once the bus is ready:
/// let finished = request.read_ready(bus)?;
/// # Ok(())
/// # }
/// ```
pub struct Request {
    serial: u32,
}

impl Request {
    /// Flush requests and check for the reply on a dedicated connection.
    pub fn read_ready(&self, bus: &mut Connection) -> io::Result<bool> {
        match self.read_reply(bus)? {
            Some(reply) if reply.kind == Kind::Error => {
                Err(io::Error::other(reply.error_name.unwrap_or_default()))
            }
            Some(_) => Ok(true),
            None => Ok(false),
        }
    }

    fn read_reply(&self, bus: &mut Connection) -> io::Result<Option<Message>> {
        bus.flush()?;
        Ok(bus
            .poll_read()?
            .into_iter()
            .find(|reply| reply.reply_serial == Some(self.serial)))
    }
}

/// One command waiting for a logind reply on a dedicated bus.
///
/// ```no_run
/// # fn example(poll: &stilra_sys::event::Poll) -> std::io::Result<()> {
/// let mut request = stilra_login::RequestKind::Lock.connect(poll, 1)?;
/// if poll.wait()? == 1 && request.ready(poll)? {
///     println!("Lock request accepted");
/// }
/// # Ok(())
/// # }
/// ```
pub struct PendingRequest {
    bus: Connection,
    request: Request,
    token: u64,
}

impl PendingRequest {
    /// Use the poll provided at connection time. Drop this request once it completes.
    pub fn ready(&mut self, poll: &Poll) -> io::Result<bool> {
        let writing = self.bus.wants_write();

        if self.request.read_ready(&mut self.bus)? {
            return Ok(true);
        }

        if writing != self.bus.wants_write() {
            poll.interest(self.bus.as_fd(), self.token, true, self.bus.wants_write())?;
        }

        Ok(false)
    }
}

fn error_text(reply: &Message) -> String {
    let name = reply.error_name.as_deref().unwrap_or("error");

    match reply.body.first() {
        Some(Value::String(text)) => format!("{name}: {text}"),
        _ => name.to_owned(),
    }
}

pub(super) fn brightness(owner: &str, path: &str, device: &str, raw: u32) -> Message {
    stilra_dbus::Proxy::new(path, SESSION).call(
        owner,
        "SetBrightness",
        vec![
            Value::String("backlight".into()),
            Value::String(device.into()),
            Value::U32(raw),
        ],
    )
}
