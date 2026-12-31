use super::{CONTROLS, Tiles, View, indicator, slot_of};
use crate::popup::Control;
impl crate::Screen {
    pub fn update_controls(
        &mut self,
        services: &panel_session::services::Services,
        indicators: &[Option<panel_session::providers::Indicator>; 10],
    ) {
        if self.rail.is_none() {
            return;
        }

        self.set_tiles(Tiles::from_services(services.view(), indicators));

        let battery = services.system.battery();

        self.set_header(battery);

        if self.drawer == Some(View::Section(Control::Battery)) {
            self.dirty[0] = true;
        }

        let Some(rail) = &self.rail else { return };

        if self.drawer.is_none() {
            return;
        }

        for (index, control) in CONTROLS.into_iter().enumerate() {
            let indicator = indicator(services.view(), indicators, control);
            let subtitle = control.subtitle(services.view());
            let active = control.active(services.view());
            let old = &mut self.control_values[index];

            if old.indicator != indicator || old.subtitle != subtitle || old.active != active {
                old.indicator = indicator;
                old.subtitle.clear();
                old.subtitle.push_str(&subtitle);
                old.active = active;
                self.dirty[rail.widgets.len() + 4 + index] = true;
                self.dirty[0] |= self.drawer == Some(View::Section(Control::Media));
            }
        }
    }

    /// Keeps the header battery pill current: a new level repaints the header, a battery
    /// that comes or goes repaints the whole dashboard because rows move.
    fn set_header(&mut self, battery: Option<panel_system::battery::Battery>) {
        if self.battery == battery {
            return;
        }

        let moved = self.resource_usage().is_none() && self.battery.is_some() != battery.is_some();
        self.battery = battery;

        if battery.is_none() && self.drawer == Some(View::Section(Control::Battery)) {
            self.close_drawer();
            return;
        }

        let Some(rail) = &self.rail else { return };

        if moved {
            self.dirty[0] = true;
        } else {
            self.dirty[rail.widgets.len() + 2] = true;
        }
    }

    pub fn drawer_tiles(&self) -> Tiles {
        match self.drawer {
            Some(View::Section(control)) => {
                let mut shown = [false; CONTROLS.len()];

                if let Some(slot) = slot_of(control) {
                    shown[slot] = self.tiles.shown(slot);
                }

                Tiles {
                    shown,
                    ..self.tiles
                }
            }
            _ => self.tiles,
        }
    }

    /// Applies a tile set after hardware or services changed, repainting the
    /// whole drawer because remaining tiles move.
    pub fn set_tiles(&mut self, tiles: Tiles) {
        if self.tiles == tiles {
            return;
        }

        let media_changed = self.tiles.media != tiles.media;
        let other_changed = self.tiles.shown != tiles.shown;
        self.tiles = tiles;
        if media_changed {
            self.playback = Default::default();
            if matches!(
                self.drawer,
                Some(View::Dashboard | View::Section(Control::Media))
            ) {
                self.drawer_input.hit = None;
                self.drawer_input.pointer = Default::default();
                self.dirty[0] = true;
            }
        }
        if !other_changed {
            return;
        }

        match self.drawer {
            Some(View::Dashboard) => {}
            Some(View::Section(control)) => {
                if slot_of(control).is_some_and(|slot| !tiles.shown(slot)) {
                    self.close_drawer();
                }

                return;
            }
            None => return,
        }

        self.dirty[0] = true;
        self.drawer_input.hit = None;
        self.drawer_input.pointer = Default::default();

        if self
            .drawer_input
            .focus
            .current()
            .is_some_and(|slot| slot < CONTROLS.len() && !tiles.shown(slot))
        {
            self.drawer_input.focus.set(None);
        }

        let detail_slot = match self.detail {
            Some(crate::popup::Detail::Status(control)) => {
                CONTROLS.iter().position(|item| *item == control)
            }
            _ => None,
        };

        if detail_slot.is_some_and(|slot| !tiles.shown(slot)) {
            self.detail = None;
        }
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn header_focus_survives_tile_and_media_changes() {
    let mut screen = crate::Screen::default();
    screen.dirty.push(false);
    screen.drawer = Some(View::Dashboard);
    screen.session_actions = super::Header {
        lock: true,
        power: true,
    };
    for slot in screen.session_actions.slots() {
        screen.drawer_input.focus.set(Some(slot));
        let mut tiles = screen.tiles;
        tiles.shown[slot_of(Control::Microphone).unwrap()] = false;
        screen.set_tiles(tiles);
        tiles.media.length = Some(42);
        screen.set_tiles(tiles);
        screen.set_tiles(Tiles::all());
        assert_eq!(screen.drawer_input.focus.current(), Some(slot));
    }
}

#[test]
fn reverse_wrap_reaches_last_visible_header() {
    let mut screen = crate::Screen::default();
    screen.drawer = Some(View::Dashboard);
    screen.session_actions.power = true;
    screen.tiles.shown[0] = false;
    let last = screen.session_actions.slots().last();
    assert_eq!(screen.drawer_step(last, true), Some(1));
    assert_eq!(screen.drawer_step(Some(1), false), last);
}
