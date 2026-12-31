//! Native ZeroTier popover UI, navigation, rename editor, painting, and service client state.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod input;
mod paint;
mod watch;

use panel_system::zerotier::{self, Command, Handle, Snapshot, Watch};
use std::{collections::VecDeque, io, rc::Rc};
use stilra_app::text_field;
use stilra_ui::{Brush, Rect};

#[derive(Default)]
pub struct Service {
    current: Rc<Snapshot>,
    pending: Option<Command>,
    sender: Option<Handle>,
    watching: Watch,
    /// Whether other members may be contacted, true only on a member list.
    probing: bool,
    /// Renames that arrived while another command was unanswered.
    queued: VecDeque<Command>,
    /// A failed nickname, waiting to become a desktop notification.
    notice: Option<String>,
}

impl Service {
    #[inline]
    pub fn current(&self) -> &Rc<Snapshot> {
        &self.current
    }

    /// A nickname failure to announce through the notifications service, once.
    #[inline]
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// Start watching ZeroTier snapshots on the given runtime.
    pub fn start_watch<S: 'static>(
        &mut self,
        runtime: &mut stilra_app::Runtime<'_, S>,
        get: fn(&mut S) -> &mut Service,
    ) -> io::Result<()> {
        let mailbox = runtime.model_mailbox(move |state, snapshot| get(state).receive(snapshot))?;
        self.sender = Some(zerotier::watch(move |snapshot| {
            mailbox.send(snapshot).is_ok()
        })?);
        Ok(())
    }

    pub fn receive(&mut self, mut snapshot: Snapshot) {
        let _stall = stilra_log::StallGuard::start("panel-zerotier", "receive", 50);
        // A poll or an intermediate transition must not unlock an outstanding command.
        if self.pending == snapshot.reply.take() {
            self.pending = None;
        }
        self.keep_members(&mut snapshot);
        if let Some(text) = snapshot.name_failure.take() {
            self.notice = Some(text);
        }
        if *self.current != snapshot {
            self.current = Rc::new(snapshot);
        }

        if self.pending.is_none()
            && let Some(next) = self.queued.pop_front()
        {
            self.send(next);
        }
    }

    pub fn submit(&mut self, view: &mut input::View, command: Command) {
        let joining = matches!(command, Command::Join(_));
        if self.send(command) && joining {
            view.field = input::Field::default();
            view.navigate(input::Page::List);
        }
    }

    pub fn send(&mut self, command: Command) -> bool {
        let _stall = stilra_log::StallGuard::start("panel-zerotier", "send", 50);
        if self.pending.is_some() {
            if matches!(command, Command::Nickname(..)) {
                self.queued.push_back(command);
            }

            return false;
        }
        if self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(command.clone()).is_ok())
        {
            self.pending = Some(command);
            true
        } else {
            stilra_log::warn!("zerotier", "ZeroTier service unavailable for command");
            Rc::make_mut(&mut self.current).error = Some("ZeroTier service unavailable".into());
            false
        }
    }
}

#[derive(Default)]
pub struct Panel {
    pub view: input::View,
    pub data: Rc<Snapshot>,
}

impl Panel {
    #[inline]
    pub fn reserved_height(&self) -> i32 {
        self.view.reserved_height(&self.data)
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.view.height(&self.data)
    }

    #[inline]
    pub fn paint(&mut self, brush: &mut Brush, area: Rect, visible: Rect) {
        self.view.paint(brush, area, visible, &self.data);
    }

    pub fn advance(&mut self, now: u64, focused: bool) -> (Option<u64>, bool) {
        let mut dirty = self.view.advance(now);
        let mut deadline = self.view.deadline();
        if let Some(edit) = self.view.edit() {
            let (caret, damage) = text_field::advance(edit, focused, now);
            dirty |= damage.is_some();
            deadline = deadline.into_iter().chain(caret).min();
        }
        (deadline, dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use panel_system::zerotier::Health;
    use std::sync::mpsc;

    #[test]
    fn intervening_poll_and_transition_do_not_unlock_a_second_command() {
        let (sender, inbox) = mpsc::channel();
        let mut service = Service {
            sender: Some(Handle::detached(sender)),
            ..Default::default()
        };
        service.send(Command::Start);
        assert_eq!(inbox.try_recv(), Ok(Command::Start));
        service.receive(Snapshot::default());
        service.send(Command::Start);
        assert!(inbox.try_recv().is_err());
        service.receive(Snapshot {
            health: Health::Starting,
            ..Default::default()
        });
        service.send(Command::Stop);
        assert!(inbox.try_recv().is_err());
        service.receive(Snapshot {
            health: Health::Online,
            reply: Some(Command::Start),
            ..Default::default()
        });
        service.send(Command::Stop);
        assert_eq!(inbox.try_recv(), Ok(Command::Stop));
        drop(inbox);
        service.receive(Snapshot {
            reply: Some(Command::Stop),
            ..Default::default()
        });
        service.send(Command::Start);
        assert!(service.current.error.is_some());
        assert!(service.pending.is_none());
    }

    #[test]
    fn only_the_network_page_counts_as_a_member_list() {
        use input::Page;
        let mut view = input::View::default();
        assert_eq!(view.listed_network(), None);
        view.page = Page::Join;
        assert_eq!(view.listed_network(), None);
        view.page = Page::Details("0123456789abcdef".into(), None);
        assert_eq!(view.listed_network(), Some("0123456789abcdef"));
        view.page = Page::Details("0123456789abcdef".into(), Some("deadbeef01".into()));
        assert_eq!(view.listed_network(), None);
    }
}
