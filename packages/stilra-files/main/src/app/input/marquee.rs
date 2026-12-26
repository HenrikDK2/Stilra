use std::collections::HashSet;

mod edge;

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
    /// Where the drag began, its y in list content, so scrolling stretches the rectangle.
    start: (i32, i32),
    /// The whole rectangle in list content, also the part scrolled out of view.
    content: Rect,
    scroll_due: Option<u64>,
    before: HashSet<EntryId>,
    mode: Mode,
    active: bool,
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

        let modifiers = self.input.mods;

        let mode = if modifiers.ctrl() {
            Mode::Toggle
        } else if modifiers.shift() {
            Mode::Add
        } else {
            Mode::Replace
        };
        self.input.marquee = Some(Marquee {
            region: RegionSelection::new(area),
            start: (x, y + self.list.scroll),
            content: Rect::default(),
            scroll_due: None,
            before: HashSet::new(),
            mode,
            active: false,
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
            // The wheel scrolls the list under the drag, which follows in `refresh_marquee`.
            PointerEvent::Scroll { .. } => return false,
            PointerEvent::Move { x, y } => self.move_marquee(x as i32, y as i32),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                x,
                y,
            } => {
                self.move_marquee(x as i32, y as i32);
                let marquee = self.input.marquee.take().expect("checked above");

                if let Some(area) = marquee.rect() {
                    self.damage.add(area);
                }

                if marquee.active {
                    let view = self.layout.list;
                    let entries = &self.list.entries;
                    if let Some(first) = view
                        .visible_in(entries.visible().len(), 0, marquee.content)
                        .find(|&index| {
                            marquee.content.intersects(view.cell(index, 0))
                                && entries.selected(entries.visible()[index])
                        })
                    {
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

    /// Stretch the rectangle to the pointer again after the list scrolled under it.
    pub(in crate::app) fn refresh_marquee(&mut self) {
        if self.input.marquee.is_some() {
            let (x, y) = self.input.at;
            self.move_marquee(x, y);
        }
    }

    fn move_marquee(&mut self, x: i32, y: i32) {
        self.input.at = (x, y);
        let (view, scroll) = (self.layout.list, self.list.scroll);
        let bounds = view.area();
        let marquee = self.input.marquee.as_mut().expect("active marquee");
        let (start_x, start_y) = (marquee.start.0, marquee.start.1 - scroll);

        if !marquee.active && start_x.abs_diff(x).max(start_y.abs_diff(y)) < 5 {
            return;
        }

        if !std::mem::replace(&mut marquee.active, true) {
            marquee.before.extend(self.list.entries.selection());
            if matches!(marquee.mode, Mode::Replace) {
                self.list.entries.clear_selection();
                self.damage.add(bounds);
                self.damage.add(self.layout.footer);
            }
        }

        let old = marquee.rect().unwrap_or_default();
        marquee.region = RegionSelection::new(bounds);
        marquee.region.press(start_x, start_y);
        marquee.region.motion(x, y);
        let shown = marquee.rect().unwrap_or_default();

        if old != shown {
            self.damage.add(old.union(shown));
        }

        let x = x.clamp(bounds.x, bounds.right());
        let (top, bottom) = (
            marquee.start.1.min(y + scroll),
            marquee.start.1.max(y + scroll),
        );
        let (left, right) = (start_x.min(x), start_x.max(x));
        let content = Rect::new(left, top, (right - left).max(1), (bottom - top).max(1));
        let before = std::mem::replace(&mut marquee.content, content);
        self.schedule_marquee_scroll(y);

        if before == content {
            return;
        }

        let marquee = self.input.marquee.as_mut().expect("active marquee");
        let area = content.offset(0, -scroll);
        let entries = &mut self.list.entries;
        let count = entries.visible().len();

        for index in changed_rows(view, count, before, content) {
            let id = entries.visible()[index];
            let cell = view.cell(index, scroll);
            let inside = area.intersects(cell);

            let selected = match marquee.mode {
                Mode::Replace => inside,
                Mode::Add => inside || marquee.before.contains(&id),
                Mode::Toggle => inside ^ marquee.before.contains(&id),
            };

            if entries.selected(id) != selected {
                entries.select(id, true);
                let shown = cell.intersection(bounds);
                if !shown.is_empty() {
                    self.damage.add(shown);
                }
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

/// Vertical scrolling changes membership only at the two ends of the range.
fn changed_rows(
    view: stilra_app::ui::ViewportGrid,
    count: usize,
    old: Rect,
    new: Rect,
) -> impl Iterator<Item = usize> {
    let previous = view.visible_in(count, 0, old);
    let next = view.visible_in(count, 0, new);
    let start = previous.start.min(next.start);
    let end = previous.end.max(next.end);
    let common = previous.start.max(next.start)..previous.end.min(next.end);
    if old.is_empty() {
        return next.chain(0..0);
    }
    if old.x != new.x || old.width != new.width || common.is_empty() {
        return (start..end).chain(0..0);
    }
    (start..common.start).chain(common.end..end)
}

#[test]
fn edge_scroll_and_reversal_touch_only_changed_rows() {
    use stilra_app::ui::ViewportGrid;
    let view = ViewportGrid::in_rect(Rect::new(0, 0, 500, 500)).row_height(30);
    let long = Rect::new(1, 0, 200, 3_000_000);
    let short = Rect::new(1, 0, 200, 2_999_970);
    for (a, b) in [(long, short), (short, long)] {
        assert_eq!(
            changed_rows(view, 100_000, a, b).collect::<Vec<_>>(),
            [99_999]
        );
    }

    assert_eq!(
        changed_rows(view, 100_000, short, Rect::new(1, 0, 250, 3_000_000)).count(),
        100_000
    );
}
