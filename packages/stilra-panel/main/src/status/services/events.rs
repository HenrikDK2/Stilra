use super::{MEDIA, TRAY};
use crate::Content;
use std::{
    cell::RefCell,
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_app::{EventService, Interest};
/// Registers service interests without moving panel snapshots out of frame content.
pub struct ServiceEvents<'a>(pub &'a RefCell<Content>);

impl EventService for ServiceEvents<'_> {
    type Event = ();

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        let content = self.0.borrow();
        let services = &content.services;

        for source in services.system.fds() {
            visit(
                source.key << 2,
                source.fd,
                Interest {
                    readable: source.readable,
                    writable: source.writable,
                    priority: source.priority,
                },
            );
        }

        for source in services.media.fds() {
            visit(
                (source.key << 2) | MEDIA,
                source.fd,
                Interest {
                    writable: source.writable_interest,
                    ..Interest::READ
                },
            );
        }

        if let Some(tray) = &services.tray {
            visit(
                TRAY,
                tray.as_fd(),
                Interest {
                    writable: tray.wants_write(),
                    ..Interest::READ
                },
            );
        }
    }

    fn ready(&mut self, key: u32) -> io::Result<Option<()>> {
        let changed = self
            .0
            .borrow_mut()
            .timed("dispatch", |content| content.services.dispatch(key))?;

        Ok(changed.then_some(()))
    }
}
