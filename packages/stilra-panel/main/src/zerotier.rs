//! ZeroTier panel integration: thin Wayland/Screen/State glue delegating to `panel-zerotier-ui`.
mod events;

use crate::{
    Screen, State,
    dashboard::popup::Detail,
    rail::widgets::{Kind, Rail},
};
use panel_system::zerotier::Watch;
use std::rc::Rc;

pub(crate) use panel_zerotier_ui::{Panel, Service, input};

impl State {
    /// A nickname failure to announce through the notifications service, once.
    pub(crate) fn take_zerotier_notice(&mut self) -> Option<String> {
        self.zerotier.take_notice()
    }

    pub(crate) fn watch_zerotier(
        &mut self,
        runtime: &mut stilra_app::Runtime<'_, Self>,
    ) -> crate::Result<()> {
        self.zerotier
            .start_watch(runtime, |state| &mut state.zerotier)
    }

    /// A name being edited when its popup goes away is saved, like leaving the field.
    fn save_closed_renames(&mut self) {
        let mut saved = Vec::new();
        for (_, screen) in self.screens.iter_mut() {
            if screen.detail != Some(Detail::ZeroTier) {
                saved.extend(screen.zerotier.view.finish_rename(true));
            }
        }
        for command in saved {
            self.zerotier.send(command);
        }
    }

    /// The most the worker may do: live data on a visible member list, events
    /// while the popup is open elsewhere, nothing when it is closed.
    pub(crate) fn sync_zerotier_watch(&mut self) {
        self.save_closed_renames();
        let mut watch = Watch::Closed;
        for (_, screen) in self.screens.iter() {
            if screen.detail != Some(Detail::ZeroTier) {
                continue;
            }
            match screen.zerotier.view.listed_network() {
                Some(network) => {
                    watch = Watch::Members(network.to_owned());
                    break;
                }
                None => watch = Watch::Open,
            }
        }
        self.zerotier.watch(watch);
    }
}

impl Rail {
    pub(crate) fn zerotier_index(&self) -> usize {
        self.widgets.len() - 1 - crate::rail::widgets::status::SLOTS
    }
}

impl Screen {
    pub(crate) fn sync_zerotier(&mut self, service: &Service) {
        if !Rc::ptr_eq(&self.zerotier.data, service.current()) {
            self.zerotier.view.refresh(service.current());
            self.zerotier.data = service.current().clone();
            if !service.current().visible {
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
        rail::widgets::Plan,
        session::desktop::Desktop,
        status::providers::{Indicator, Status},
    };
    use panel_system::zerotier::Snapshot;

    #[test]
    fn rail_cell_tracks_visibility_independently_of_other_indicators() {
        struct Empty;
        impl Status for Empty {
            fn indicators(&self) -> [Option<Indicator>; 10] {
                [None; 10]
            }
        }
        let mut screen = Screen::default();
        screen.rail = Some(Rail::new(800, Plan::default(), &Desktop::default(), &Empty));
        let rail = screen.rail.as_ref().unwrap();
        let index = rail.zerotier_index();
        screen.dirty = vec![false; rail.widgets.len() + 1];
        assert!(rail.widgets[index].kind == Kind::Hidden);

        let mut service = Service::default();
        service.receive(Snapshot {
            visible: true,
            ..Snapshot::default()
        });
        screen.sync_zerotier(&service);
        assert!(matches!(
            screen.rail.as_ref().unwrap().widgets[index].kind,
            Kind::ZeroTier {
                running: false,
                open: false
            }
        ));
        assert!(screen.dirty[index + 1]);

        service.receive(Snapshot::default());
        screen.sync_zerotier(&service);
        assert!(screen.rail.as_ref().unwrap().widgets[index].kind == Kind::Hidden);
    }
}
