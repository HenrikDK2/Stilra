use stilra_panel_protocol::panel::wm_panel_v1::SessionAction;
use stilra_raster::IconKind;
use stilra_ui::{
    Rect,
    interact::{Direction, Edge, step_row},
    widgets::IconButton,
};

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
    pub fn shown(self) -> bool {
        self.lock || self.power
    }

    pub fn slots(self) -> impl DoubleEndedIterator<Item = usize> {
        [self.lock.then_some(LOCK), self.power.then_some(POWER)]
            .into_iter()
            .flatten()
    }

    pub fn buttons(self, row: Rect) -> impl Iterator<Item = (usize, IconButton)> {
        IconButton::trailing(
            row,
            GAP,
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
    pub fn set_session_actions(&mut self, actions: Header) {
        if self.session_actions == actions {
            return;
        }

        self.session_actions = actions;

        if self.drawer.is_some() {
            if let Some(full) = self.dirty.first_mut() {
                *full = true;
            }

            self.drawer_click = None;
            self.drawer_pointer = Default::default();
            self.drawer_focus.set(None);
        }
    }

    /// Keep the default focus on the controls and include the header in keyboard navigation.
    pub fn drawer_step(&self, from: Option<usize>, forward: bool) -> Option<usize> {
        let slots = self.tiles.slots().chain(self.session_actions.slots());

        step_row(slots, from, Direction::from_forward(forward), Edge::First)
    }
}
