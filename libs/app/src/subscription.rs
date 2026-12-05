//! Dynamic service subscriptions. Only adapters see descriptors or readiness keys.
use std::{
    cell::RefCell,
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    sync::{Arc, Weak},
};

use crate::{Runtime, wl::Poll};

/// Readiness requested by a service for one source.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Interest {
    pub readable: bool,
    pub writable: bool,
    pub priority: bool,
}

impl Interest {
    pub const READ: Self = Self {
        readable: true,
        writable: false,
        priority: false,
    };
}

/// Service adapter boundary. Each key identifies one open file description.
/// On reconnect, issue a fresh key even if Linux reused the descriptor number.
pub trait EventService {
    type Event;
    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest));
    fn ready(&mut self, key: u32) -> io::Result<Option<Self::Event>>;
}

struct Watch {
    key: u32,
    descriptor: OwnedFd,
    interest: Interest,
    current: bool,
}

struct Attached<S> {
    service: S,
    poll: Weak<Poll>,
    base: u64,
    watches: Vec<Watch>,
}

impl<S: EventService> Attached<S> {
    fn refresh(&mut self) -> io::Result<()> {
        let Some(poll) = self.poll.upgrade() else {
            return Err(io::Error::other("service runtime has closed"));
        };

        for watch in &mut self.watches {
            watch.current = false;
        }

        let mut result = Ok(());
        self.service.interests(&mut |key, fd, interest| {
            if result.is_err() {
                return;
            }

            let register = |fd: BorrowedFd<'_>| {
                poll.watch_service(
                    fd,
                    self.base | u64::from(key),
                    interest.readable,
                    interest.writable,
                    interest.priority,
                )
            };

            if let Some(watch) = self.watches.iter_mut().find(|watch| watch.key == key) {
                watch.current = true;

                if watch.interest != interest {
                    result = register(watch.descriptor.as_fd());

                    if result.is_ok() {
                        watch.interest = interest;
                    }
                }
            } else {
                result = fd.try_clone_to_owned().and_then(|descriptor| {
                    register(descriptor.as_fd())?;
                    self.watches.push(Watch {
                        key,
                        descriptor,
                        interest,
                        current: true,
                    });
                    Ok(())
                });
            }
        });
        let mut index = 0;

        while index < self.watches.len() {
            if self.watches[index].current {
                index += 1;
            } else {
                poll.unwatch(self.watches[index].descriptor.as_fd())?;
                self.watches.swap_remove(index);
            }
        }

        result
    }
}

impl<S> Drop for Attached<S> {
    fn drop(&mut self) {
        if let Some(poll) = self.poll.upgrade() {
            for watch in &self.watches {
                let _ = poll.unwatch(watch.descriptor.as_fd());
            }
        }
    }
}

/// Typed state and command handle. Commands refresh interests before returning.
pub struct ServiceHandle<S>(Rc<RefCell<Attached<S>>>);

impl<S> Clone for ServiceHandle<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S: EventService> ServiceHandle<S> {
    pub fn state<R>(&self, read: impl FnOnce(&S) -> R) -> R {
        read(&self.0.borrow().service)
    }

    pub fn command<R>(&self, send: impl FnOnce(&mut S) -> io::Result<R>) -> io::Result<R> {
        let mut attached = self.0.borrow_mut();
        let result = send(&mut attached.service);
        attached.refresh()?;

        result
    }
}

impl<'a, M: 'static> Runtime<'a, M> {
    /// Attach initial sources, then route changes into the model after dispatch.
    pub fn attach<S: EventService + 'a>(
        &mut self,
        service: S,
        mut changed: impl FnMut(&mut M, S::Event) -> io::Result<()> + 'a,
    ) -> io::Result<ServiceHandle<S>> {
        let mut attached = Attached {
            service,
            poll: Arc::downgrade(&self.poll),
            base: self.source_token()?,
            watches: Vec::new(),
        };

        attached.refresh()?;
        let handle = ServiceHandle(Rc::new(RefCell::new(attached)));
        let live = handle.clone();
        self.callbacks.push(Box::new(move |model, key| {
            if let Some(event) = live.command(|service| service.ready(key))? {
                changed(model, event)?;
            }

            Ok(true)
        }));
        Ok(handle)
    }
}
