use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
pub mod context;
#[cfg(test)]
mod tests;

use files_app_state::{App, Host};
use files_dialogs::layout::HeaderButton;
use files_menu::bindings::Action;
use files_navigation::Direction;
use files_view::{grid::Zoom, paint::ScrollPaint};
use stilra_app::wl::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};

use self::context::ContextMenuImpl;
use super::{
    InputImpl, details::DetailsInputImpl, feedback::FeedbackImpl, item_click::ItemClickImpl,
    keys::KeysImpl, marquee::MarqueeImpl, modal::ModalInputImpl, scrolling::ScrollingImpl,
    sidebar_grip::SidebarGripImpl,
};
use crate::{network::pointer::NetworkPointerImpl, picker::input::PickerInputImpl};

// Linux evdev button codes carried by wl_pointer.button.
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const BTN_FORWARD: u32 = 0x115;
const BTN_BACK: u32 = 0x116;

pub trait PointerImpl {
    fn pointer(&mut self, event: PointerEvent);
    fn hover(&mut self, hovered: Option<usize>);
    fn scroll(&mut self, event: PointerEvent);
    fn click(&mut self, button: u32, x: i32, y: i32);
    fn primary_click(&mut self, at: (i32, i32), row: Option<usize>);
    fn header_click(&mut self, x: i32, y: i32);
    fn click_row(&mut self, index: usize);
}

impl<D: Host> PointerImpl for App<D> {
    fn pointer(&mut self, event: PointerEvent) {
        if matches!(event, PointerEvent::Button { pressed: true, .. }) {
            self.cancel_menu_probe();
        }

        if let PointerEvent::Scroll {
            vertical,
            notches,
            stop,
            ..
        } = event
            && self
                .picker
                .as_mut()
                .is_some_and(|p| p.page_filter(notches.1, vertical, stop.1))
        {
            self.invalidate();
            return;
        }
        if self.network_pointer(event) {
            return;
        }

        if let PointerEvent::Button {
            pressed: true,
            button,
            x,
            y,
        } = event
            && self.is_renaming()
            && (button == BUTTON_RIGHT || !self.rename_contains(x as i32, y as i32))
        {
            self.finish_name_on_click_away();
        }

        if self.details_pointer(event) || self.sidebar_grip_pointer(event) {
            self.update_main_feedback(event);
            return;
        }

        if matches!(event, PointerEvent::Button { pressed: true, .. })
            && std::mem::take(&mut self.input.sidebar_action)
        {
            self.damage.add(self.layout.sidebar);
        }

        if self.pending_menu.is_some()
            && matches!(event, PointerEvent::Button { pressed: true, .. })
        {
            self.hide_menu();
        }

        let (consumed, activated) = self.update_main_feedback(event);

        if activated && let Some((x, y)) = event.position() {
            self.click(BUTTON_LEFT, x as i32, y as i32);
            self.refresh_main_feedback();
        }

        if consumed || self.modal_pointer(event) {
            return;
        }

        if matches!(event, PointerEvent::Button { pressed: true, .. }) {
            self.sidebar.stop_scroll();
        }
        if self.text_pointer(event) || self.begin_marquee(event) {
            return;
        }

        self.item_click_pointer(event);

        if self.picker.is_none()
            && !self.flash.open()
            && (self.file_drag_pointer(event) || self.bookmark_pointer(event))
        {
            return;
        }

        if self.path_pointer(event) {
            self.input.header_click = None;
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                if self.picker.is_some()
                    && (self
                        .layout
                        .footer
                        .contains(self.input.at.0, self.input.at.1)
                        || self.layout.footer.contains(x as i32, y as i32))
                {
                    self.damage.add(self.layout.footer);
                }

                self.input.at = (x as i32, y as i32);
                self.hover(self.hovered_pointer_row());
            }
            PointerEvent::Leave => self.hover(None),
            PointerEvent::Scroll { .. } => self.scroll(event),
            PointerEvent::Button {
                pressed: true,
                button,
                x,
                y,
            } => self.click(button, x as i32, y as i32),
            _ => {}
        }
    }

    fn hover(&mut self, hovered: Option<usize>) {
        if hovered == self.list.hovered {
            return;
        }

        let previous = std::mem::replace(&mut self.list.hovered, hovered);

        if self
            .window
            .viewport
            .as_ref()
            .is_some_and(|view| view.active())
            && let ScrollPaint::Copy { pending, .. } = &mut self.scroll_paint
        {
            *pending = true;
            return;
        }

        for index in [previous, hovered].into_iter().flatten() {
            self.damage.add(
                self.layout
                    .list
                    .cell(index, self.list.scroll)
                    .intersection(self.layout.list.area()),
            );
        }
    }

    fn scroll(&mut self, event: PointerEvent) {
        let PointerEvent::Scroll { vertical, .. } = event else {
            return;
        };

        let (x, y) = self.input.at;

        if self.layout.sidebar.contains(x, y) && self.menu.is_none() {
            self.scroll_sidebar(event);
            return;
        }
        if !self.layout.items.contains(x, y) || self.menu.is_some() {
            return;
        }

        if self.input.mods.ctrl() {
            if vertical != 0.0 {
                self.zoom_items(if vertical < 0.0 { Zoom::In } else { Zoom::Out });
            }

            return;
        }

        self.scroll_list(event);
    }

    fn click(&mut self, button: u32, x: i32, y: i32) {
        self.grab_scroll();

        if self.picker.is_some() && (button != BUTTON_LEFT || self.picker_click(x, y)) {
            return;
        }

        if self.flash_click(button == BUTTON_LEFT, x, y) {
            return;
        }

        if self.menu.is_some() {
            self.hide_menu();
            return;
        }

        match button {
            BTN_SIDE | BTN_BACK if !self.ops.overlays_list() => self.perform(Action::Back),
            BTN_EXTRA | BTN_FORWARD if !self.ops.overlays_list() => self.perform(Action::Forward),
            BUTTON_RIGHT => self.context((x, y), self.list.hit(self.layout, x, y)),
            BUTTON_MIDDLE => {
                if let Some((path, kind)) = self
                    .list
                    .hit(self.layout, x, y)
                    .and_then(|index| self.row_path(index))
                    && kind.is_directory()
                {
                    self.spawn_window(path);
                }
            }
            BUTTON_LEFT => self.primary_click((x, y), self.list.hit(self.layout, x, y)),
            _ => {}
        }
    }

    fn primary_click(&mut self, (x, y): (i32, i32), row: Option<usize>) {
        if self.operation_click(x, y) {
            return;
        }

        if self.layout.header.contains(x, y) {
            self.header_click(x, y);
        } else if self.layout.sidebar.contains(x, y) {
            self.click_sidebar((x, y));
        } else if let Some(index) = row {
            self.click_row(index);
        } else if self.layout.items.contains(x, y) {
            self.clear_sidebar_focus();
            self.list.entries.clear_selection();
            self.list_changed();
        }

        if !self.layout.header.contains(x, y) {
            self.input.header_click = None;
        }
    }

    fn header_click(&mut self, x: i32, y: i32) {
        if let Some(view) = self.view_toggle.hit(self.layout.view_toggle(), x, y) {
            self.set_grid(view == 1);
            return;
        }

        let button = self.layout.header_button_at(x, y);

        if button.is_some_and(|button| !self.header_button_enabled(button)) {
            return;
        }

        match button {
            Some(HeaderButton::Back) => self.relative_navigation(Direction::Back),
            Some(HeaderButton::Forward) => self.relative_navigation(Direction::Forward),
            Some(HeaderButton::Up) => self.relative_navigation(Direction::Visit),
            Some(HeaderButton::Search) => self.perform(Action::Filter),
            Some(HeaderButton::Minimize) => self.window.role.toplevel().set_minimized(),
            Some(HeaderButton::Close) => self.window.closed = true,
            _ if self.layout.path.contains(x, y) => self.perform(Action::EditPath),
            _ => {
                let now = self.seat.button_time();

                if self
                    .input
                    .header_click
                    .replace(now)
                    .is_some_and(|previous| self.double_click(previous, now))
                {
                    self.input.header_click = None;

                    if self.window.maximized {
                        self.window.role.toplevel().unset_maximized();
                    } else {
                        self.window.role.toplevel().set_maximized();
                    }
                } else if let Some(seat) = self.seat.wl_seat() {
                    self.window.role.toplevel()._move(seat, self.seat.serial());
                }
            }
        }
    }

    fn click_row(&mut self, index: usize) {
        let Some(&id) = self.list.entries.visible().get(index) else {
            return;
        };
        self.clear_sidebar_focus();
        let mods = self.input.mods;
        let multiple = self
            .picker
            .as_ref()
            .is_none_or(|picker| picker.mode().multiple_selection());
        self.list.choose(
            index,
            self.layout,
            multiple && mods.ctrl(),
            multiple && mods.shift(),
        );
        let now = self.seat.button_time();
        let generation = self.row_generation();
        let double_click_ms = self.settings.double_click_ms;
        let twice = self
            .input
            .take_double_click(id, generation, now, |prev, cur| {
                cur.wrapping_sub(prev) <= double_click_ms
            });
        if !mods.ctrl() && !mods.shift() && (self.settings.single_click || twice) {
            self.open_row(index);
        } else {
            self.input.last_click = Some((id, generation, now));
        }

        self.list_changed();
    }
}
