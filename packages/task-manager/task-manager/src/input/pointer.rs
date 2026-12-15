use crate::{App, Hit, Item};
use stilra_app::{
    text_field,
    ui::Text,
    wl::{self, KeyMods, PointerEvent, monotonic_ns},
};

impl App {
    pub fn track_pointer(&mut self) {
        self.hover = self.pointer.map_or(Hit::None, |(x, y)| self.hit(x, y));
    }

    fn highlight(&mut self) {
        match self.hover {
            Hit::Menu(Item::Priority) => self.levels(false),
            // Only a sibling row collapses the submenu. Its padding and the
            // gap remain inert so crossing either side never clicks a row.
            Hit::Menu(_) => {
                if let Some(menu) = &mut self.menu {
                    menu.levels = None;
                    if matches!(self.focus, Hit::Level(_)) {
                        self.focus = Hit::Menu(Item::Priority);
                    }
                }
            }
            _ => {}
        }
        if self.enabled(self.hover) && matches!(self.hover, Hit::Menu(_) | Hit::Level(_)) {
            self.focus = self.hover;
        }
    }

    pub fn pointer_event(&mut self, event: PointerEvent, text: &mut Text) {
        if let Some((x, y)) = event.position() {
            self.pointer = Some((x.floor() as i32, y.floor() as i32));
            self.track_pointer();
        }
        if self.performance.active {
            match event {
                PointerEvent::Leave => self.performance.inspected = None,
                PointerEvent::Move { .. } | PointerEvent::Enter { .. } => self.inspect_graph(),
                PointerEvent::Scroll { .. } => return self.graph_wheel(event),
                _ => {}
            }
        }
        if let Hit::Divider(right) = self.pressed {
            match event {
                PointerEvent::Move { x, .. } => self.move_divider(right, x as i32, false),
                PointerEvent::Button {
                    button: wl::BUTTON_LEFT,
                    pressed: false,
                    x,
                    ..
                } => self.move_divider(right, x as i32, true),
                PointerEvent::Leave => {
                    self.pointer = None;
                    self.cancel_press();
                }
                _ => {}
            }
            return;
        }
        if self.query.pointer_dragging() || self.hover == Hit::Search {
            text_field::pointer(&mut self.query, text, event);
        }
        match event {
            PointerEvent::Leave => {
                self.hover = Hit::None;
                self.pressed = Hit::None;
                self.pointer = None;
            }
            PointerEvent::Move { .. } | PointerEvent::Enter { .. } => self.highlight(),
            PointerEvent::Button {
                button,
                pressed,
                x,
                y,
            } => self.button(button, pressed, x as i32, y as i32),
            PointerEvent::Scroll { vertical, .. } => {
                if let Some(dialog) = &mut self.dialog {
                    if let Some(list) = &mut dialog.list
                        && list.scroll.max() > 0
                    {
                        if matches!(self.focus, Hit::Property(_)) {
                            self.focus = Hit::Cancel;
                        }
                        list.scroll.feed(|s| {
                            self.feed.apply(s, event);
                        });
                    } else if vertical != 0.0 {
                        self.next_detail(vertical < 0.0);
                    }
                } else if self.menu.is_none()
                    && self
                        .pointer
                        .is_some_and(|(x, y)| self.layout.list.contains(x, y))
                {
                    self.scroll.feed(|s| {
                        self.feed.apply(s, event);
                    });
                    self.layout.scroll_px = self.scroll.offset();
                    self.track_pointer();
                }
            }
            PointerEvent::Pinch { .. } => {}
        }
    }

    fn button(&mut self, button: u32, pressed: bool, x: i32, y: i32) {
        let hit = self.hover;
        if pressed
            && let Some(menu) = &self.menu
            && !menu.bounds.contains(x, y)
            && !menu.levels.is_some_and(|r| r.contains(x, y))
        {
            self.dismiss();
            return;
        }
        if pressed
            && button == wl::BUTTON_RIGHT
            && let Hit::Row(index) = hit
        {
            self.open_menu(index, x, y);
            return;
        }
        if button != wl::BUTTON_LEFT {
            return;
        }
        if pressed {
            self.pressed = if self.enabled(hit) { hit } else { Hit::None };
            if matches!(hit, Hit::Divider(_)) {
                self.begin_resize(x);
            } else if hit == Hit::Search {
                self.open_search();
            }
        } else if std::mem::take(&mut self.pressed) == hit && self.enabled(hit) {
            if let Hit::Row(index) = hit {
                if self.visible[index].group() {
                    self.toggle_group(index);
                    return;
                }
                let key = self.row(index).key;
                let now = monotonic_ns();
                let double = self
                    .click
                    .take()
                    .is_some_and(|(id, at)| id == key && now.saturating_sub(at) <= 400_000_000);
                self.select(index, self.mods);
                if double && self.mods.held() == KeyMods::NONE {
                    self.popup_action(Hit::Details);
                } else {
                    self.click = Some((key, now));
                }
            } else {
                self.focus = hit;
                self.activate(hit);
            }
        }
    }
}
