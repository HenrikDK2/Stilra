use crate::{BusSource, Connection, Message};
use std::{io, sync::Arc};
use stilra_sys::event::Poll;

/// A service model on a shared D-Bus connection. Recreate it when the
/// connection closes. Models track their own well-known name owners.
///
/// ```no_run
/// use stilra_dbus::{Connection, Service};
/// fn attach<S: Service>(bus: &mut Connection) -> std::io::Result<S> {
///     S::connect(bus)
/// }
/// ```
pub trait Service: Sized {
    type Event;

    fn connect(bus: &mut Connection) -> io::Result<Self>;

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Self::Event>;
}

/// One service on a dedicated, poll-driven bus.
///
/// ```no_run
/// use std::sync::Arc;
/// use stilra_dbus::{Connection, Service, ServiceSource};
/// use stilra_sys::event::Poll;
///
/// fn connect<S: Service>(poll: Arc<Poll>) -> std::io::Result<ServiceSource<S>> {
///     ServiceSource::connect(Connection::system()?, poll, 0)
/// }
/// ```
pub struct ServiceSource<S> {
    model: S,
    source: BusSource,
}

impl<S: Service> ServiceSource<S> {
    pub fn connect(mut bus: Connection, poll: Arc<Poll>, token: u64) -> io::Result<Self> {
        let model = S::connect(&mut bus)?;
        let source = BusSource::new(bus, poll, token)?;

        Ok(Self { model, source })
    }

    pub fn model(&self) -> &S {
        &self.model
    }

    pub fn command<R>(
        &mut self,
        send: impl FnOnce(&mut S, &mut Connection) -> io::Result<R>,
    ) -> io::Result<R> {
        self.source.command(|bus| send(&mut self.model, bus))
    }

    /// Deliver each model result in receive order. The observer sees the original message.
    pub fn ready(
        &mut self,
        mut observe: impl FnMut(&Message),
        mut event: impl FnMut(S::Event),
    ) -> io::Result<()> {
        self.source.command(|bus| {
            bus.flush()?;

            for mut message in bus.poll_read()? {
                observe(&message);
                event(self.model.on_message(bus, &mut message)?);
            }

            Ok(())
        })
    }
}
