//! Follow the owner's view file while the popover is open, so new devices,
//! bans and networks show without polling. No inotify instance otherwise.
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_app::{EventService, Interest, ServiceHandle};
use stilra_sys::inotify::Watch;

use super::Sharing;
use files_ops::devices::sharing::People;

#[derive(Default)]
pub struct OwnerWatch {
    key: u32,
    watch: Option<Watch>,
}

impl OwnerWatch {
    pub fn open(&mut self) -> io::Result<()> {
        let Some(path) = files_ops::devices::sharing::watched() else {
            return Ok(());
        };
        if self.watch.is_none() {
            self.watch = Some(Watch::new(&path)?);
            self.key = self.key.wrapping_add(1);
        }
        Ok(())
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.watch = None;
        Ok(())
    }
}

impl EventService for OwnerWatch {
    type Event = ();

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        if let Some(watch) = &self.watch {
            visit(self.key, watch.as_fd(), Interest::READ);
        }
    }

    fn ready(&mut self, key: u32) -> io::Result<Option<()>> {
        match &mut self.watch {
            Some(watch) if key == self.key => Ok(watch.changed()?.then_some(())),
            _ => Ok(None),
        }
    }
}

impl Sharing {
    /// `false` when nothing changed, such as after the popover's own change,
    /// whose reply already carried the new view.
    pub fn refresh_people(&mut self, people: People) -> bool {
        let before = self.lines();
        let Some(status) = &mut self.status else {
            return false;
        };
        if status.people == people {
            return false;
        }
        status.people = people;
        self.adopt_invited();
        if let Some(account) = &self.page
            && self.person(account).is_none()
        {
            self.page = None;
        }
        let after = self.lines();
        if self
            .popup
            .as_ref()
            .is_some_and(|p| before.get(p.line) != after.get(p.line))
        {
            self.popup = None;
        }
        true
    }
}

pub type Owners = ServiceHandle<OwnerWatch>;
