use crate::{EventService, Interest, pulse::Link};
use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
};

fn sources(link: &Link) -> impl Iterator<Item = (u32, BorrowedFd<'_>, bool)> {
    let client = link.client.as_ref().map(|client| client.fd().as_raw_fd());
    link.fds().map(move |(fd, writable)| {
        let key = if Some(fd.as_raw_fd()) == client {
            link.generation()
        } else {
            0
        };
        (key, fd, writable)
    })
}

impl EventService for Link {
    type Event = ();

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        for (key, fd, writable) in sources(self) {
            visit(
                key,
                fd,
                Interest {
                    writable,
                    ..Interest::READ
                },
            );
        }
    }

    fn ready(&mut self, key: u32) -> io::Result<Option<()>> {
        let fd = sources(self)
            .find(|(source, _, _)| *source == key)
            .map(|(_, fd, _)| fd.as_raw_fd());
        Ok(fd.filter(|&fd| self.dispatch(fd)).map(|_| ()))
    }
}
