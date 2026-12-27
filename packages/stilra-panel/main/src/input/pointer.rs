//! Right click and scroll: secondary actions on rail icons and dashboard rows.

use super::SurfaceKey;
use crate::{
    State,
    dashboard::drawer::{Command, SLIDERS, has_chevron},
    dashboard::popup::{Control, Detail},
    rail::widgets::Kind,
};

impl State {
    /// Right click: the secondary action of the rail icon under the pointer, or the
    /// detail of the dashboard row under it.
    pub(super) fn secondary_click(&mut self, key: SurfaceKey) {
        let Some(screen) = self.screens.get_mut(key.output) else {
            return;
        };

        if key.popup {
            return;
        }

        if let Some(hit) = screen.drawer_input.hit {
            if crate::dashboard::drawer::CONTROLS
                .get(hit.index)
                .copied()
                .is_some_and(has_chevron)
            {
                screen.drawer_detail(hit.index);
            }

            return;
        }

        if let Some(control) = screen.hovered_control() {
            screen.commands.push(Command::Secondary(control));
        }
    }

    /// Scroll: months in the calendar, the level of a slider row or of the volume and
    /// brightness icons. `vertical` is positive down.
    pub(super) fn scroll(&mut self, key: SurfaceKey, event: stilra_wlclient::PointerEvent) {
        let Some(screen) = self.screens.get_mut(key.output) else {
            return;
        };

        if !key.popup && screen.scroll_card(self.seat.position(), event) {
            return;
        }
        let stilra_wlclient::PointerEvent::Scroll { vertical, .. } = event else {
            return;
        };
        if vertical == 0. {
            return;
        }
        let direction: i8 = if vertical > 0. { -1 } else { 1 };

        if key.popup {
            if screen.detail == Some(Detail::Live)
                && let Some(popup) = &mut screen.popup
            {
                self.live.scroll(vertical);
                popup.dirty = true;
            }

            if screen.detail == Some(Detail::Calendar)
                && let Some(popup) = &mut screen.popup
                && popup
                    .revealed_position(Some(self.seat.position()))
                    .is_some()
            {
                screen.calendar.month.step(-i32::from(direction));
                screen.calendar.keep_focus_visible();
                popup.dirty = true;
            }

            return;
        }

        let control = match screen.drawer_input.hit {
            Some(hit) if SLIDERS.contains(&hit.index) => {
                Some(crate::dashboard::drawer::CONTROLS[hit.index])
            }
            Some(_) => None,
            None => screen.hovered_control(),
        };

        if let Some(control @ (Control::Volume | Control::Microphone | Control::Brightness)) =
            control
        {
            screen.commands.push(Command::Step(control, direction));
        }
    }
}

impl crate::Screen {
    /// The control of the rail status icon under the pointer.
    fn hovered_control(&self) -> Option<Control> {
        let rail = self.rail.as_ref()?;
        let widget = rail.widgets.get(rail.pointer.hovered()?)?;

        match widget.kind {
            Kind::Status(indicator) => Control::from_icon(indicator.icon),
            _ => None,
        }
    }
}
