//! One service connection per seat. Each output owns its popup navigation and focus.
mod events;
pub(crate) mod input;
mod paint;
mod watch;

use crate::{
    Screen, State,
    popup::Detail,
    widgets::{Kind, Rail},
};
use panel_system::zerotier::{self, Command, Handle, Snapshot, Watch};
use std::rc::Rc;
use stilra_ui::{Brush, Rect};

#[derive(Default)]
pub(crate) struct Service {
    current: Rc<Snapshot>,
    pending: Option<Command>,
    sender: Option<Handle>,
    watching: Watch,
}

impl Service {
    fn receive(&mut self, mut snapshot: Snapshot) {
        // A poll or an intermediate transition must not unlock an outstanding command.
        if self.pending == snapshot.reply.take() {
            self.pending = None;
        }
        if *self.current != snapshot {
            self.current = Rc::new(snapshot);
        }
    }

    fn send(&mut self, command: Command) {
        if self.pending.is_some() {
            return;
        }
        if self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(command.clone()).is_ok())
        {
            self.pending = Some(command);
        } else {
            Rc::make_mut(&mut self.current).error = Some("ZeroTier service unavailable".into());
        }
    }
}

impl State {
    pub(crate) fn watch_zerotier(
        &mut self,
        runtime: &mut stilra_app::Runtime<'_, Self>,
    ) -> crate::Result<()> {
        let mailbox = runtime.model_mailbox(|state, snapshot| state.zerotier.receive(snapshot))?;
        self.zerotier.sender = Some(zerotier::watch(move |snapshot| {
            mailbox.send(snapshot).is_ok()
        })?);
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) view: input::View,
    data: Rc<Snapshot>,
}

impl Panel {
    pub(crate) fn reserved_height(&self) -> i32 {
        self.view.reserved_height(&self.data)
    }

    pub(crate) fn height(&self) -> i32 {
        self.view.height(&self.data)
    }

    pub(crate) fn paint(&mut self, brush: &mut Brush, area: Rect, visible: Rect) {
        self.view.paint(brush, area, visible, &self.data);
    }
}

impl Rail {
    pub(crate) fn zerotier_index(&self) -> usize {
        self.widgets.len() - 1 - crate::widgets::status::SLOTS
    }
}

impl Screen {
    pub(crate) fn sync_zerotier(&mut self, service: &Service) {
        if !Rc::ptr_eq(&self.zerotier.data, &service.current) {
            self.zerotier.view.refresh(&service.current);
            self.zerotier.data = service.current.clone();
            if !service.current.visible {
                if self.detail == Some(Detail::ZeroTier) {
                    self.detail = None;
                }
                if self.after_drawer == Some(Detail::ZeroTier) {
                    self.after_drawer = None;
                }
            }
            self.repaint_zerotier();
        }
        self.apply_zerotier();
    }

    pub(crate) fn apply_zerotier(&mut self) {
        let Some(rail) = &mut self.rail else {
            return;
        };
        let index = rail.zerotier_index();
        let kind = if self.zerotier.data.visible {
            Kind::ZeroTier {
                running: self.zerotier.data.health.running(),
                open: self.detail == Some(Detail::ZeroTier),
            }
        } else {
            Kind::Hidden
        };
        let previous = rail.widgets[index].kind;
        if previous == kind {
            return;
        }
        rail.widgets[index].kind = kind;
        self.dirty[index + 1] = true;
        if kind == Kind::Hidden {
            rail.forget_pointer(index);
            rail.focus.forget(index);
        }
        if (previous == Kind::Hidden) != (kind == Kind::Hidden)
            && let Some(damage) = rail.layout_indicators()
        {
            self.damage_indicators(damage);
        }
    }

    pub(crate) fn repaint_zerotier(&mut self) {
        if let Some(popup) = &mut self.popup
            && popup.detail == Detail::ZeroTier
        {
            popup.dirty = true;
        }
    }

    pub(crate) fn toggle_zerotier(&mut self) {
        if self.after_drawer == Some(Detail::ZeroTier) {
            self.after_drawer = None;
        } else if self.detail == Some(Detail::ZeroTier) {
            self.detail = None;
        } else {
            self.zerotier.view = Default::default();
            self.tip_hovered(None);
            if self.drawer.is_some() {
                self.close_drawer();
                self.after_drawer = Some(Detail::ZeroTier);
            } else {
                self.detail = Some(Detail::ZeroTier);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        desktop::Desktop,
        providers::{Indicator, Status},
        widgets::Plan,
    };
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
    fn watching_sends_each_change_once_and_a_closed_popup_sends_nothing() {
        let (sender, inbox) = mpsc::channel();
        let mut service = Service {
            sender: Some(Handle::detached(sender)),
            ..Default::default()
        };
        for _ in 0..3 {
            service.watch(Watch::Closed);
        }
        assert!(inbox.try_recv().is_err(), "closed is the starting state");
        let members = Watch::Members("0123456789abcdef".into());
        service.watch(members.clone());
        service.watch(members.clone());
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(members)));
        assert!(inbox.try_recv().is_err());
        service.watch(Watch::Open);
        service.watch(Watch::Closed);
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(Watch::Open)));
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(Watch::Closed)));
        assert!(
            service.pending.is_none(),
            "watching never locks the buttons"
        );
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
        view.page = Page::Details("0123456789abcdef".into(), Some("0123456789".into()));
        assert_eq!(
            view.listed_network(),
            None,
            "a member's own page is not the list"
        );
    }

    struct Empty;
    impl Status for Empty {
        fn indicators(&self) -> [Option<Indicator>; 10] {
            [None; 10]
        }
    }

    #[test]
    fn rail_cell_tracks_visibility_independently_of_other_indicators() {
        let mut service = Service::default();
        let mut screen = Screen::default();
        let rail = Rail::new(800, Plan::default(), &Desktop::default(), &Empty);
        let index = rail.zerotier_index();
        assert!(rail.widgets[index].invisible());
        screen.dirty = vec![false; rail.widgets.len() + 4];
        screen.rail = Some(rail);
        service.receive(Snapshot {
            visible: true,
            health: Health::Online,
            ..Default::default()
        });
        screen.sync_zerotier(&service);
        let rail = screen.rail.as_mut().unwrap();
        rail.update_status(Empty.indicators(), (None, Some(4)), |_| {});
        let (x, y) = rail.widgets[index].rect.center();
        assert_eq!(rail.hit(x, y), Some(index));
        screen.toggle_zerotier();
        screen.sync_zerotier(&service);
        assert!(matches!(
            screen.rail.as_ref().unwrap().widgets[index].kind,
            Kind::ZeroTier {
                running: true,
                open: true
            }
        ));
        screen.focus_rail(Some(index));
        service.receive(Snapshot::default());
        screen.sync_zerotier(&service);
        assert!(screen.detail.is_none());
        let rail = screen.rail.unwrap();
        assert!(rail.widgets[index].invisible());
        assert!(rail.focus.current().is_none());
    }
}
