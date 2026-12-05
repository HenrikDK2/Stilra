//! Share a single nonblocking system bus among typed service models.
use std::{
    cell::{Cell, RefCell},
    io,
    os::fd::AsFd,
    rc::Rc,
    sync::Weak,
};

use stilra_dbus::{Connection, Message};

use crate::{Runtime, wl::Poll};

pub use stilra_bluetooth::Bluetooth;
pub use stilra_network::Network;
pub use stilra_upower::BatteryMonitor;

/// A state model that watches one D-Bus service on a shared connection.
pub trait SystemModel {
    fn attach(bus: &mut Connection) -> io::Result<Self>
    where
        Self: Sized;
    fn dispatch(&mut self, bus: &mut Connection, message: &mut Message) -> io::Result<bool>;
}

macro_rules! system_model {
    ($model:ty) => {
        impl SystemModel for $model {
            fn attach(bus: &mut Connection) -> io::Result<Self> {
                Self::attach(bus)
            }
            fn dispatch(
                &mut self,
                bus: &mut Connection,
                message: &mut Message,
            ) -> io::Result<bool> {
                self.dispatch(bus, message)
            }
        }
    };
}
system_model!(Network);
system_model!(Bluetooth);
system_model!(BatteryMonitor);

struct Bus {
    connection: RefCell<Connection>,
    writable: Cell<bool>,
    poll: Weak<Poll>,
    token: u64,
}

impl Bus {
    fn update<R>(&self, action: impl FnOnce(&mut Connection) -> io::Result<R>) -> io::Result<R> {
        let mut bus = self.connection.borrow_mut();
        let result = action(&mut bus);
        let writable = bus.wants_write();

        if self.writable.get() != writable {
            let poll = self
                .poll
                .upgrade()
                .ok_or_else(|| io::Error::other("system bus runtime closed"))?;
            poll.interest(bus.as_fd(), self.token, true, writable)?;
            self.writable.set(writable);
        }

        result
    }
}

/// State and command access to one model on the app's shared system bus.
pub struct SystemHandle<S> {
    bus: Rc<Bus>,
    state: Rc<RefCell<S>>,
}

impl<S> SystemHandle<S> {
    pub fn state<R>(&self, read: impl FnOnce(&S) -> R) -> R {
        read(&self.state.borrow())
    }

    pub fn command<R>(
        &self,
        send: impl FnOnce(&mut S, &mut Connection) -> io::Result<R>,
    ) -> io::Result<R> {
        self.bus
            .update(|bus| send(&mut self.state.borrow_mut(), bus))
    }
}

type Listener<'a, M> = Box<dyn FnMut(&mut Message, &mut M) -> io::Result<()> + 'a>;

pub(crate) struct SystemBus<'a, M> {
    bus: Rc<Bus>,
    listeners: Rc<RefCell<Vec<Listener<'a, M>>>>,
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Attach a service to the system bus, opening it only on first use.
    pub fn system<S: SystemModel + 'a>(
        &mut self,
        mut changed: impl FnMut(&mut M, &SystemHandle<S>) + 'a,
    ) -> io::Result<SystemHandle<S>> {
        if self.system_bus.is_none() {
            let token = self.source_token()?;
            let connection = Connection::system()?;
            let writable = connection.wants_write();
            self.poll
                .watch_service(connection.as_fd(), token, true, writable, false)?;
            let bus = Rc::new(Bus {
                connection: RefCell::new(connection),
                writable: Cell::new(writable),
                poll: std::sync::Arc::downgrade(&self.poll),
                token,
            });
            let shared = SystemBus {
                bus: bus.clone(),
                listeners: Rc::default(),
            };

            let listeners = shared.listeners.clone();
            self.callbacks.push(Box::new(move |model, _| {
                let messages = bus.update(|connection| {
                    connection.flush()?;
                    connection.poll_read()
                })?;

                for mut message in messages {
                    for listener in listeners.borrow_mut().iter_mut() {
                        listener(&mut message, model)?;
                    }
                }

                Ok(true)
            }));
            self.system_bus = Some(shared);
        }

        let shared = self.system_bus.as_ref().unwrap();
        let bus = shared.bus.clone();
        let state = Rc::new(RefCell::new(bus.update(S::attach)?));
        let handle = SystemHandle {
            bus: bus.clone(),
            state: state.clone(),
        };

        let callback_handle = SystemHandle {
            bus: bus.clone(),
            state: state.clone(),
        };

        shared
            .listeners
            .borrow_mut()
            .push(Box::new(move |message, model| {
                if bus.update(|connection| state.borrow_mut().dispatch(connection, message))? {
                    changed(model, &callback_handle);
                }

                Ok(())
            }));
        Ok(handle)
    }
}
