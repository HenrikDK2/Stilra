//! Typed services on the runtime’s shared system and session buses.
use std::{
    cell::{Cell, RefCell},
    io,
    rc::{Rc, Weak},
};

use stilra_dbus::{BusReady, ConnectService, Message, ReconnectingBus, Service, ServiceBus};

use crate::Runtime;

#[cfg(test)]
mod tests;

#[cfg(feature = "system-services")]
pub use stilra_bluetooth::Bluetooth;
#[cfg(feature = "system-services")]
pub use stilra_network_client::Network;
#[cfg(feature = "system-services")]
pub use stilra_upower::BatteryMonitor;

pub(crate) const SYSTEM_TOKEN: u64 = (u32::MAX as u64 - 2) << u32::BITS;
pub(crate) const SESSION_TOKEN: u64 = (u32::MAX as u64 - 1) << u32::BITS;

/// One model event or a change in the underlying connection.
///
/// ```text
/// use stilra_app_runtime::system_bus::ServiceEvent;
/// let event = ServiceEvent::<bool>::Disconnected(std::io::ErrorKind::UnexpectedEof);
/// ```
pub enum ServiceEvent<E> {
    Message(E),
    BatchComplete,
    Disconnected(io::ErrorKind),
    Reconnected,
}

type Observer<'a, M, S> = Box<dyn FnMut(&mut M, ServiceEvent<<S as Service>::Event>) + 'a>;
type MessageObserver<'a, M> = Box<dyn FnMut(&mut M, &Message) + 'a>;

#[derive(Clone, Copy)]
enum Activation {
    Dormant,
    Active,
    Failed(io::ErrorKind),
}

struct Subscription<'a, M, S: Service> {
    activation: Cell<Activation>,
    model: RefCell<Option<S>>,
    observer: RefCell<Option<Observer<'a, M, S>>>,
    messages: RefCell<Option<MessageObserver<'a, M>>>,
}

impl<M, S: Service> Subscription<'_, M, S> {
    fn attach(&self, bus: &mut ReconnectingBus) -> io::Result<()> {
        match bus.command(S::attach_bus) {
            Ok(model) => {
                self.model.replace(Some(model));
                self.activation.set(Activation::Active);
                Ok(())
            }
            Err(error) => {
                self.activation.set(Activation::Failed(error.kind()));
                Err(error)
            }
        }
    }
}

/// State and command access to one service on the runtime’s shared bus.
///
/// ```no_run
/// use stilra_app_runtime::Runtime;
/// use stilra_dbus::Service;
///
/// fn inspect<S: Service + 'static>(runtime: &Runtime<'_, ()>) -> std::io::Result<()> {
///     let service = S::connect(runtime)?;
///     service.on_event(|_app, _event| {});
///     Ok(())
/// }
/// ```
pub struct SystemHandle<'a, M, S: Service> {
    bus: Weak<RefCell<ReconnectingBus>>,
    subscription: Rc<Subscription<'a, M, S>>,
}

impl<'a, M, S: Service> SystemHandle<'a, M, S> {
    /// Activate a prepared service at the caller's startup boundary.
    ///
    /// Success includes waiting for a connection. Check [Self::state] for a model.
    /// A failed attachment may have queued registrations. Subsequent starts return
    /// its error kind without replaying them. A fresh connection retries attachment.
    pub fn start(&self) -> io::Result<()> {
        static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        match self.subscription.activation.get() {
            Activation::Active => return Ok(()),
            Activation::Failed(kind) => return Err(kind.into()),
            Activation::Dormant => {}
        }

        let bus = self.bus.upgrade().ok_or(io::ErrorKind::NotConnected)?;
        let mut bus = bus.borrow_mut();

        let started = bus.start()?;
        crate::profiling::phase_once("startup:dbus", &SEEN);

        if started {
            return self.subscription.attach(&mut bus);
        }

        self.subscription.activation.set(Activation::Active);
        Ok(())
    }

    pub fn state<R>(&self, read: impl FnOnce(&S) -> R) -> Option<R> {
        self.subscription.model.borrow().as_ref().map(read)
    }

    pub fn command<R>(
        &self,
        send: impl FnOnce(&mut S, &mut stilra_dbus::Connection) -> io::Result<R>,
    ) -> io::Result<R> {
        let bus = self.bus.upgrade().ok_or(io::ErrorKind::NotConnected)?;
        let mut model = self.subscription.model.borrow_mut();
        let model = model.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        bus.borrow_mut().command(|bus| send(model, bus))
    }

    /// Deliver service events in receive order before the runtime updates the app.
    pub fn on_event(&self, observer: impl FnMut(&mut M, ServiceEvent<S::Event>) + 'a) {
        self.subscription.observer.replace(Some(Box::new(observer)));
    }

    /// Observe incoming messages before this service consumes their contents.
    pub fn observe_messages(&self, observer: impl FnMut(&mut M, &Message) + 'a) {
        self.subscription.messages.replace(Some(Box::new(observer)));
    }
}

enum Update<'m> {
    Message(&'m mut Message),
    BatchComplete,
    Clear,
    Attach,
    Disconnected(io::ErrorKind),
    Reconnected,
}

type Listener<'a, M> =
    Box<dyn FnMut(&mut M, Update<'_>, &RefCell<ReconnectingBus>) -> io::Result<bool> + 'a>;

pub(crate) struct SystemBus<'a, M> {
    bus: Rc<RefCell<ReconnectingBus>>,
    listeners: Vec<Listener<'a, M>>,
}

impl<M> SystemBus<'_, M> {
    pub(crate) fn ready(&mut self, model: &mut M) -> io::Result<()> {
        let ready = self.bus.borrow_mut().ready()?;

        match ready {
            BusReady::Messages(messages) if !messages.is_empty() => {
                for mut message in messages {
                    self.publish(model, Update::Message(&mut message))?;
                }

                self.publish(model, Update::BatchComplete)?;
            }
            BusReady::Disconnected(reason) => {
                self.publish(model, Update::Clear)?;
                self.publish(model, Update::Disconnected(reason))?;
                let connected = self.bus.borrow_mut().recover()?;

                if connected {
                    self.reconnected(model)?;
                }
            }
            BusReady::Reconnected => self.reconnected(model)?,
            BusReady::Idle | BusReady::Messages(_) => {}
        }

        Ok(())
    }

    fn reconnected(&mut self, model: &mut M) -> io::Result<()> {
        // Finish attaching all listeners before notifying the successful ones.
        let attached = self.publish(model, Update::Attach);
        attached.and(self.publish(model, Update::Reconnected))
    }

    fn publish(&mut self, model: &mut M, update: Update<'_>) -> io::Result<()> {
        let mut update = update;
        let mut first_error = None;
        let mut remaining = self.listeners.len();
        self.listeners.retain_mut(|listener| {
            remaining -= 1;

            if first_error.is_some() && !matches!(update, Update::Attach) {
                return true;
            }

            // A model can move data into its cache. Leave the original for later models.
            let mut copy;

            let update = match &mut update {
                Update::Message(message) if remaining > 0 => {
                    copy = (**message).clone();
                    Update::Message(&mut copy)
                }
                Update::Message(message) => Update::Message(message),
                Update::BatchComplete => Update::BatchComplete,
                Update::Clear => Update::Clear,
                Update::Attach => Update::Attach,
                Update::Disconnected(reason) => Update::Disconnected(*reason),
                Update::Reconnected => Update::Reconnected,
            };

            match listener(model, update, &self.bus) {
                Ok(live) => live,
                Err(error) => {
                    first_error.get_or_insert(error);
                    true
                }
            }
        });

        first_error.map_or(Ok(()), Err)
    }
}

impl<'a, M: 'static, S: Service + 'a> ConnectService<S> for &Runtime<'a, M> {
    type Handle = SystemHandle<'a, M, S>;

    fn connect_service(self) -> io::Result<Self::Handle> {
        let handle = self.prepare_service()?;
        handle.start()?;

        Ok(handle)
    }
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Register a service but defer opening its bus until the handle starts.
    pub fn prepare_service<S: Service + 'a>(&self) -> io::Result<SystemHandle<'a, M, S>> {
        let (slot, token) = match S::BUS {
            ServiceBus::System => (&self.system_bus, SYSTEM_TOKEN),
            ServiceBus::Session => (&self.session_bus, SESSION_TOKEN),
        };

        let mut slot = slot.borrow_mut();

        if slot.is_none() {
            *slot = Some(SystemBus {
                bus: Rc::new(RefCell::new(ReconnectingBus::prepare(
                    S::BUS,
                    self.poll.clone(),
                    token,
                )?)),
                listeners: Vec::new(),
            });
        }

        Ok(slot.as_mut().expect("filled above").subscribe())
    }
}

impl<'a, M: 'static> SystemBus<'a, M> {
    fn subscribe<S: Service + 'a>(&mut self) -> SystemHandle<'a, M, S> {
        let subscription = Rc::new(Subscription::<M, S> {
            activation: Cell::new(Activation::Dormant),
            model: RefCell::default(),
            observer: RefCell::default(),
            messages: RefCell::default(),
        });

        let weak = Rc::downgrade(&subscription);
        self.listeners.push(Box::new(move |app, update, bus| {
            let Some(subscription) = weak.upgrade() else {
                return Ok(false);
            };

            if matches!(subscription.activation.get(), Activation::Dormant) {
                return Ok(true);
            }

            let event = match update {
                Update::Message(message) => {
                    if let Some(observer) = subscription.messages.borrow_mut().as_mut() {
                        observer(app, message);
                    }

                    let mut state = subscription.model.borrow_mut();
                    let Some(state) = state.as_mut() else {
                        return Ok(true);
                    };

                    let event = bus
                        .borrow_mut()
                        .command(|bus| state.on_message(bus, message))?;
                    ServiceEvent::Message(event)
                }
                Update::BatchComplete => ServiceEvent::BatchComplete,
                Update::Clear => {
                    subscription.model.replace(None);
                    return Ok(true);
                }
                Update::Attach => {
                    subscription.attach(&mut bus.borrow_mut())?;
                    return Ok(true);
                }
                Update::Disconnected(reason) => ServiceEvent::Disconnected(reason),
                Update::Reconnected if subscription.model.borrow().is_none() => return Ok(true),
                Update::Reconnected => ServiceEvent::Reconnected,
            };

            if let Some(observer) = subscription.observer.borrow_mut().as_mut() {
                observer(app, event);
            }

            Ok(true)
        }));

        SystemHandle {
            bus: Rc::downgrade(&self.bus),
            subscription,
        }
    }
}
