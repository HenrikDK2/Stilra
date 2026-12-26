use stilra_raster::IconKind;
use stilra_ui::{Rect, widgets::Button};
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::SessionAction;

const LOCK: usize = super::CONTROLS.len();
const POWER: usize = LOCK + 1;
const GAP: i32 = 8;

/// Dashboard actions advertised by the compositor.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Header {
    pub lock: bool,
    pub power: bool,
}

impl Header {
    pub fn slots(self) -> impl Iterator<Item = usize> {
        [self.lock.then_some(LOCK), self.power.then_some(POWER)]
            .into_iter()
            .flatten()
    }

    pub fn buttons(self, row: Rect) -> impl Iterator<Item = (usize, Button<'static>)> {
        Button::trailing(
            row,
            GAP,
            190,
            [
                (LOCK, self.lock.then_some(IconKind::Lock)),
                (POWER, self.power.then_some(IconKind::Power)),
            ],
        )
    }

    pub fn action(self, slot: usize) -> Option<SessionAction> {
        match slot {
            LOCK if self.lock => Some(SessionAction::Lock),
            POWER if self.power => Some(SessionAction::Power),
            _ => None,
        }
    }
}

impl crate::Screen {
    pub fn drawer_battery(&self) -> Option<panel_system::battery::Battery> {
        match self.drawer {
            Some(
                super::View::Dashboard
                | super::View::Section(crate::dashboard::popup::Control::Battery),
            ) => self.battery,
            _ => None,
        }
    }

    pub fn drawer_actions(&self) -> Header {
        if self.drawer == Some(super::View::Dashboard) {
            self.session_actions
        } else {
            Header::default()
        }
    }

    pub fn resource_usage(&self) -> Option<stilra_os::usage::Usage> {
        (self.drawer == Some(super::View::Dashboard)).then_some(self.usage)
    }

    pub fn set_resource_usage(&mut self, usage: stilra_os::usage::Usage) {
        if self.usage == usage {
            return;
        }

        self.usage = usage;

        if self.drawer == Some(super::View::Dashboard)
            && let Some(rail) = &self.rail
        {
            self.dirty[rail.widgets.len() + 2] = true;
        }
    }

    pub fn set_session_actions(&mut self, actions: Header) {
        if self.session_actions == actions {
            return;
        }

        self.session_actions = actions;

        if self.drawer == Some(super::View::Dashboard) {
            if let Some(full) = self.dirty.first_mut() {
                *full = true;
            }

            self.drawer_input.hit = None;
            self.drawer_input.pointer = Default::default();
            self.drawer_input.focus.set(None);
        }
    }

    /// Keep the default focus on the controls and include the header in keyboard navigation.
    pub fn drawer_step(&self, from: Option<usize>, forward: bool) -> Option<usize> {
        let tiles = self.drawer_tiles();
        let slots = || tiles.slots().chain(self.drawer_actions().slots());

        match from {
            Some(at) if forward => slots().find(|&slot| slot > at).or_else(|| slots().next()),
            Some(at) => slots()
                .take_while(|&slot| slot < at)
                .last()
                .or_else(|| slots().last()),
            None if forward => slots().next(),
            None => slots().last(),
        }
    }
}
