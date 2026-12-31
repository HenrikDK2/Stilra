//! Right click and scroll: secondary actions on rail icons and dashboard rows.

use panel_dashboard::{
    Control, Detail,
    drawer::{CONTROLS, Command, SLIDERS, has_chevron},
};
use panel_dashboard_ui::live::Capture;
use panel_render::Screen;
use stilra_wlclient::PointerEvent;

/// Right click: the secondary action of the rail icon under the pointer, or the
/// detail of the dashboard row under it.
pub fn secondary_click(screen: &mut Screen, popup: bool) {
    if popup {
        return;
    }

    if let Some(hit) = screen.drawer_input.hit {
        if CONTROLS.get(hit.index).copied().is_some_and(has_chevron) {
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
pub fn scroll(
    screen: &mut Screen,
    popup: bool,
    position: (f64, f64),
    live: &mut Capture,
    event: PointerEvent,
) {
    if !popup && screen.scroll_card(position, event) {
        return;
    }
    let PointerEvent::Scroll { vertical, .. } = event else {
        return;
    };
    if vertical == 0. {
        return;
    }
    let direction: i8 = if vertical > 0. { -1 } else { 1 };

    if popup {
        if screen.detail == Some(Detail::Live)
            && let Some(popup) = &mut screen.popup
        {
            live.scroll(vertical);
            popup.dirty = true;
        }

        if screen.detail == Some(Detail::Calendar)
            && let Some(popup) = &mut screen.popup
            && popup.revealed_position(Some(position)).is_some()
        {
            screen.calendar.month.step(-i32::from(direction));
            screen.calendar.keep_focus_visible();
            popup.dirty = true;
        }

        return;
    }

    let control = match screen.drawer_input.hit {
        Some(hit) if SLIDERS.contains(&hit.index) => Some(CONTROLS[hit.index]),
        Some(_) => None,
        None => screen.hovered_control(),
    };

    if let Some(control @ (Control::Volume | Control::Microphone | Control::Brightness)) = control {
        screen.commands.push(Command::Step(control, direction));
    }
}
