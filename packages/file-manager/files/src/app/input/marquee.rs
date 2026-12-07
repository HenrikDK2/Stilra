use std::collections::HashSet;

use files_core::EntryId;
use stilra_app::{
    ui::{Rect, RegionSelection},
    wl::{BUTTON_LEFT, PointerEvent},
};

use crate::app::App;

enum Mode {
    Replace,
    Add,
    Toggle,
}

pub(super) struct Marquee {
    region: RegionSelection,
    start: (i32, i32),
    before: HashSet<EntryId>,
    mode: Mode,
    active: bool,
    first: Option<usize>,
}

impl Marquee {
    fn rect(&self) -> Option<Rect> {
        self.region
            .rect()
            .map(|area| Rect::new(area.x, area.y, area.width.max(1), area.height.max(1)))
    }
}

impl App {
    pub(in crate::app) fn marquee_rect(&self) -> Option<Rect> {
        self.input.marquee.as_ref()?.rect()
    }

    pub(super) fn begin_marquee(&mut self, event: PointerEvent) -> bool {
        let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
        else {
            return false;
        };
        let (x, y) = (x as i32, y as i32);
        let area = self.layout.list.area();

        if !area.contains(x, y)
            || self.list.hit(self.layout, x, y).is_some()
            || self.picker.is_some()
            || self.menu.is_some()
            || self.flash.open()
            || self.ops.overlays_list()
        {
            return false;
        }

        let mut region = RegionSelection::new(area);
        region.press(x, y);
        let modifiers = self.input.mods;

        let mode = if modifiers.ctrl() {
            Mode::Toggle
        } else if modifiers.shift() {
            Mode::Add
        } else {
            Mode::Replace
        };
        self.input.marquee = Some(Marquee {
            region,
            start: (x, y),
            before: self.list.entries.selection().collect(),
            mode,
            active: false,
            first: None,
        });
        self.input.last_click = None;
        self.input.header_click = None;
        self.clear_sidebar_focus();
        self.hover(None);
        self.refresh_main_feedback();

        true
    }

    pub(in crate::app) fn update_marquee(&mut self, event: PointerEvent) -> bool {
        if self.input.marquee.is_none() {
            return false;
        }

        match event {
            PointerEvent::Move { x, y } => self.move_marquee(x as i32, y as i32),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                x,
                y,
            } => {
                self.move_marquee(x as i32, y as i32);
                let marquee = self.input.marquee.take().unwrap();

                if let Some(area) = marquee.rect() {
                    self.damage.add(area);
                }

                if marquee.active {
                    if let Some(first) = marquee.first {
                        self.list.anchor = Some(first);
                        self.list.cursor = Some(first);
                    }
                } else if matches!(marquee.mode, Mode::Replace) {
                    self.list.entries.clear_selection();
                    self.list_changed();
                }

                self.hover(self.hovered_pointer_row());
                self.refresh_main_feedback();
            }
            PointerEvent::Leave | PointerEvent::Button { pressed: true, .. } => {
                self.cancel_marquee();
            }
            _ => {}
        }

        true
    }

    fn move_marquee(&mut self, x: i32, y: i32) {
        self.input.at = (x, y);
        let marquee = self.input.marquee.as_mut().unwrap();
        let (start_x, start_y) = marquee.start;

        if !marquee.active && start_x.abs_diff(x).max(start_y.abs_diff(y)) < 5 {
            return;
        }

        if !std::mem::replace(&mut marquee.active, true) && matches!(marquee.mode, Mode::Replace) {
            self.list.entries.clear_selection();
            self.damage.add(self.layout.list.area());
            self.damage.add(self.layout.footer);
        }

        let old = marquee.rect().unwrap_or_default();
        marquee.region.motion(x, y);
        let area = marquee.rect().unwrap_or_default();

        if old == area {
            return;
        }

        self.damage.add(old.union(area));
        marquee.first = None;
        let view = self.layout.list;
        let entries = &mut self.list.entries;

        for index in view.visible(entries.visible().len(), self.list.scroll) {
            let id = entries.visible()[index];
            let cell = view.cell(index, self.list.scroll).intersection(view.area());
            let inside = !area.is_empty() && area.intersects(cell);

            let selected = match marquee.mode {
                Mode::Replace => inside,
                Mode::Add => inside || marquee.before.contains(&id),
                Mode::Toggle => inside ^ marquee.before.contains(&id),
            };

            if inside && selected {
                marquee.first.get_or_insert(index);
            }

            if entries.selected(id) != selected {
                entries.select(id, true);
                self.damage.add(cell);
                self.damage.add(self.layout.footer);
            }
        }
    }

    pub(in crate::app) fn cancel_marquee(&mut self) -> bool {
        let Some(marquee) = self.input.marquee.take() else {
            return false;
        };

        if marquee.active {
            self.list.entries.clear_selection();

            for id in marquee.before {
                self.list.entries.select(id, true);
            }

            self.list_changed();
        }

        self.refresh_main_feedback();

        true
    }
}
