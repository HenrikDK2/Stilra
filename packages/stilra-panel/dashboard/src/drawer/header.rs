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
