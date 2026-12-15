use crate::{BusEndpoint, BusSource, Connection, Message, ServiceBus};
use std::{io, sync::Arc};
use stilra_sys::event::Poll;

/// Readiness from a bus connection or its socket replacement watch.
///
/// ```text
/// use stilra_dbus::BusReady;
/// assert!(matches!(BusReady::Idle, BusReady::Idle));
/// ```
pub enum BusReady {
    Messages(Vec<Message>),
    Disconnected(io::ErrorKind),
    Reconnected,
    Idle,
}

/// A poll-driven bus that watches its filesystem socket only after a loss.
///
/// ```no_run
/// # use std::sync::Arc;
/// # use stilra_sys::event::Poll;
/// use stilra_dbus::{ReconnectingBus, ServiceBus};
/// let bus = ReconnectingBus::connect(ServiceBus::System, Arc::new(Poll::new()?), 0)?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ReconnectingBus {
    source: Option<BusSource>,
    started: bool,
    endpoint: BusEndpoint,
    poll: Arc<Poll>,
    token: u64,
}

impl ReconnectingBus {
    pub fn connect(bus: ServiceBus, poll: Arc<Poll>, token: u64) -> io::Result<Self> {
        let mut bus = Self::prepare(bus, poll, token)?;
        let connection = bus.endpoint.connect()?;
        bus.install(connection)?;
        bus.started = true;

        Ok(bus)
    }

    pub fn prepare(bus: ServiceBus, poll: Arc<Poll>, token: u64) -> io::Result<Self> {
        let endpoint = match bus {
            ServiceBus::System => BusEndpoint::new(bus)?,
            ServiceBus::Session => {
                BusEndpoint::session_services(crate::connection::session_address()?)
            }
        };

        Ok(Self::at(endpoint, poll, token))
    }

    fn at(endpoint: BusEndpoint, poll: Arc<Poll>, token: u64) -> Self {
        Self {
            source: None,
            started: false,
            endpoint,
            poll,
            token,
        }
    }

    pub fn command<R>(
        &mut self,
        send: impl FnOnce(&mut Connection) -> io::Result<R>,
    ) -> io::Result<R> {
        self.source
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .command(send)
    }

    pub fn start(&mut self) -> io::Result<bool> {
        if !self.started {
            let connected = match self.endpoint.connect() {
                Ok(connection) => {
                    self.install(connection)?;
                    true
                }
                Err(_) => self.recover()?,
            };

            self.started = true;
            return Ok(connected);
        }

        Ok(self.source.is_some())
    }

    pub fn ready(&mut self) -> io::Result<BusReady> {
        if let Some(source) = &mut self.source {
            return match source.read() {
                Ok(messages) => Ok(BusReady::Messages(messages)),
                Err(error) => {
                    self.source = None;
                    Ok(BusReady::Disconnected(error.kind()))
                }
            };
        }

        if let Some(connection) = self.endpoint.ready() {
            self.install(connection)?;
            Ok(BusReady::Reconnected)
        } else {
            Ok(BusReady::Idle)
        }
    }

    /// Arm replacement watches and try connecting once.
    pub fn recover(&mut self) -> io::Result<bool> {
        match self.endpoint.recover() {
            Ok(connection) => {
                self.install(connection)?;
                Ok(true)
            }
            Err(_) => {
                for watch in self.endpoint.watches() {
                    self.poll.watch(watch, self.token)?;
                }

                Ok(false)
            }
        }
    }

    fn install(&mut self, connection: Connection) -> io::Result<()> {
        self.source = Some(BusSource::new(connection, self.poll.clone(), self.token)?);
        Ok(())
    }
}

#[cfg(feature = "test-support")]
impl crate::testing::TestBus {
    /// Prepare a session transport against this private daemon without changing the environment.
    pub fn reconnecting_session(&self, poll: Arc<Poll>, token: u64) -> ReconnectingBus {
        ReconnectingBus::at(
            BusEndpoint::session_services(self.address().into()),
            poll,
            token,
        )
    }
}
