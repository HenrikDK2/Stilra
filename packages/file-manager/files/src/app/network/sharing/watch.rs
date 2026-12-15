//! Follow the owner's view file while the popover is open, so new devices,
//! bans and networks show without polling. No inotify instance otherwise.
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_app::{EventService, Interest, Runtime, ServiceHandle};
use stilra_sys::inotify::Watch;

use super::{Action, App, Sharing};
use files_ops::devices::sharing::People;

#[derive(Default)]
pub(in crate::app::network) struct OwnerWatch {
    key: u32,
    watch: Option<Watch>,
}

impl OwnerWatch {
    fn open(&mut self) -> io::Result<()> {
        let Some(path) = files_ops::devices::sharing::watched() else {
            return Ok(());
        };
        if self.watch.is_none() {
            self.watch = Some(Watch::new(&path)?);
            self.key = self.key.wrapping_add(1);
        }
        Ok(())
    }

    fn close(&mut self) -> io::Result<()> {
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

impl App {
    pub(in crate::app) fn register_owner_watch(
        &mut self,
        runtime: &mut Runtime<'static, Self>,
    ) -> io::Result<()> {
        let handle = runtime.attach(OwnerWatch::default(), |app, ()| {
            app.owner_view_changed();
            Ok(())
        })?;
        self.network.owners = Some(handle);
        Ok(())
    }

    /// Start or stop following the view with the popover.
    pub(in crate::app::network) fn follow_owner_view(&mut self, open: bool) {
        let Some(handle) = &self.network.owners else {
            return;
        };
        let result = handle.command(|watch| if open { watch.open() } else { watch.close() });
        if let Err(error) = result {
            stilra_log::info!("network", "sharing view watch failed: {error}");
        }
    }

    /// Take people, devices and networks straight from the view; Samba is
    /// asked again only when the view can't be read. A request in flight may
    /// answer with an older view, so read again after it.
    fn owner_view_changed(&mut self) {
        let Some(sharing) = self.network.active.sharing_mut() else {
            self.follow_owner_view(false);
            return;
        };
        if sharing.pending.is_none()
            && sharing.status.is_some()
            && let Some(people) = files_ops::devices::sharing::people_now()
        {
            if sharing.refresh_people(people) {
                self.invalidate();
                self.refresh_sharing_cursor();
            }
            return;
        }
        self.request_sharing(Action::Inspect);
    }
}

impl Sharing {
    /// `false` when nothing changed, such as after the popover's own change,
    /// whose reply already carried the new view.
    pub(super) fn refresh_people(&mut self, people: People) -> bool {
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

pub(in crate::app::network) type Owners = ServiceHandle<OwnerWatch>;
