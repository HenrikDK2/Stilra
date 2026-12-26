mod navigation;
mod pointer;
use crate::{App, Hit, Item, Request};
use stilra_app::{
    keymap::{self as key, Binding},
    text_field,
    wl::{KeyEvent, KeyMods, monotonic_ns},
};

fn cycle(current: Hit, items: &[Hit], reverse: bool) -> Hit {
    let n = items.len();
    let index = items.iter().position(|&item| item == current);
    items[match (index, reverse) {
        (Some(i), true) => (i + n - 1) % n,
        (Some(i), false) => (i + 1) % n,
        (None, true) => n - 1,
        (None, false) => 0,
    }]
}

impl App {
    pub(crate) fn open_search(&mut self) {
        if self.performance.active {
            self.switch(Hit::Processes);
        }
        self.focus = Hit::Search;
        self.query.restart_caret(monotonic_ns());
    }

    fn end_key(&mut self, mods: KeyMods) {
        self.activate(if mods.shift() {
            Hit::Menu(Item::ForceEnd)
        } else {
            Hit::End
        });
    }

    fn activate(&mut self, hit: Hit) {
        if !self.enabled(hit) {
            return;
        }
        match hit {
            Hit::Reset if self.error.is_some() => {
                self.error = None;
                self.loading = true;
                self.request = Some(Request::Retry);
            }
            Hit::Clear | Hit::Reset => {
                self.open_search();
                self.query.clear();
                if hit == Hit::Reset {
                    self.filter = 0;
                    self.paused = false;
                }
                self.rebuild(true);
            }
            Hit::Processes | Hit::Performance | Hit::Card(_) | Hit::TimeRange(_) | Hit::NextGpu => {
                self.switch(hit)
            }
            Hit::Pause => self.paused = !self.paused,
            Hit::Close => self.request = Some(Request::Close),
            Hit::Minimize => self.request = Some(Request::Minimize),
            Hit::Filter(i) => {
                self.filter = i;
                self.rebuild(true);
            }
            Hit::Column(i) => self.sort_by(i),
            Hit::Search | Hit::None | Hit::Row(_) => {}
            _ => self.popup_action(hit),
        }
    }

    fn tab(&mut self, reverse: bool) {
        if self.performance.active {
            let items: Vec<_> = self
                .layout
                .title_controls()
                .chain(self.charts().controls())
                .map(|(hit, _)| hit)
                .filter(|&hit| self.enabled(hit))
                .collect();
            self.focus = cycle(self.focus, &items, reverse);
            if self.focus == Hit::Search {
                self.query.restart_caret(monotonic_ns());
            }
            return;
        }
        let mut items: Vec<_> = self
            .layout
            .controls()
            .map(|(hit, _)| hit)
            .filter(|&hit| self.enabled(hit))
            .collect();
        if self.visible.is_empty() {
            if self.enabled(Hit::Reset) {
                items.push(Hit::Reset);
            }
        } else {
            items.push(Hit::Row(self.current().unwrap_or(self.scroll.first())));
        }
        self.focus = cycle(self.focus, &items, reverse);
        if self.focus == Hit::Search {
            self.query.restart_caret(monotonic_ns());
        }
        if let Hit::Row(_) = self.focus {
            self.return_to_table();
        }
    }

    fn popup_key(&mut self, sym: u32, mods: KeyMods) {
        self.hover = Hit::None;
        let levels = self.menu.as_ref().is_some_and(|menu| menu.levels.is_some());
        if levels && matches!(sym, key::ESC | key::LEFT) {
            if let Some(menu) = &mut self.menu {
                menu.levels = None;
            }
            self.focus = Hit::Menu(Item::Priority);
            return;
        }
        if let Some(dialog) = &mut self.dialog
            && let Some(list) = &mut dialog.list
            && list.scroll.max() > 0
        {
            let step = match sym {
                key::UP => -list.pitch(),
                key::DOWN => list.pitch(),
                key::HOME => -list.scroll.max(),
                key::END => list.scroll.max(),
                key::PAGE_UP => -dialog.body.height,
                key::PAGE_DOWN => dialog.body.height,
                _ => 0,
            };
            if step != 0 {
                if matches!(self.focus, Hit::Property(_)) {
                    self.focus = Hit::Cancel;
                }
                list.scroll
                    .feed(|s| s.scroll_by(monotonic_ns(), f64::from(step)));
                return;
            }
        }
        match sym {
            key::ESC => self.dismiss(),
            key::ENTER | 32 => self.activate(self.focus),
            key::LEFT | key::RIGHT if self.dialog.as_ref().is_some_and(|d| d.destructive()) => {
                self.focus = if sym == key::LEFT {
                    Hit::Cancel
                } else {
                    Hit::Confirm
                };
            }
            key::LEFT | key::RIGHT if self.dialog.is_some() => self.next_detail(sym == key::LEFT),
            key::RIGHT if self.focus == Hit::Menu(Item::Priority) => self.levels(true),
            key::DELETE if self.menu.is_some() => self.end_key(mods),
            99 if mods == key::CTRL && matches!(self.focus, Hit::Property(_)) => {
                self.activate(self.focus)
            }
            99 if mods.ctrl() && self.menu.is_some() => self.activate(Hit::Menu(Item::Copy)),
            key::TAB | key::UP | key::DOWN | key::HOME | key::END => {
                let mut items: Vec<Hit> = if let Some(dialog) = &self.dialog {
                    [Hit::Cancel, Hit::Confirm]
                        .into_iter()
                        .chain((0..dialog.properties().len()).map(Hit::Property))
                        .collect()
                } else if matches!(self.focus, Hit::Level(_)) {
                    (0..5).rev().map(Hit::Level).collect()
                } else {
                    Item::ORDER.iter().copied().map(Hit::Menu).collect()
                };
                items.retain(|&hit| self.enabled(hit));
                self.focus = match sym {
                    key::HOME => items[0],
                    key::END => items[items.len() - 1],
                    _ => cycle(self.focus, &items, sym == key::UP || mods.shift()),
                };
                if let Hit::Property(index) = self.focus
                    && let Some(list) = self.dialog.as_mut().and_then(|dialog| dialog.list.as_mut())
                {
                    list.scroll.reveal(index, monotonic_ns());
                }
                if matches!(self.focus, Hit::Menu(_))
                    && let Some(menu) = &mut self.menu
                {
                    menu.levels = None;
                }
            }
            _ => {}
        }
    }

    pub fn key_event(&mut self, event: KeyEvent) {
        let (mods, sym) = Binding::event(event).parts();
        if self.pressed != Hit::None {
            if sym == key::ESC {
                self.cancel_press();
            }
            return;
        }
        if event.repeated
            && self.focus != Hit::Search
            && !matches!(
                sym,
                key::LEFT | key::RIGHT | key::UP | key::DOWN | key::PAGE_DOWN | key::PAGE_UP
            )
        {
            return;
        }
        if self.menu.is_some() || self.dialog.is_some() {
            self.popup_key(sym, mods);
            return;
        }
        if mods.ctrl() && sym == key::TAB {
            self.switch(if self.performance.active {
                Hit::Processes
            } else {
                Hit::Performance
            });
            return;
        }
        if self.performance.active
            && self.focus == Hit::Search
            && !matches!(sym, key::TAB | key::ESC)
        {
            self.open_search();
        }
        if self.performance.active {
            match (mods, sym) {
                (key::CTRL, 102) => self.switch(Hit::Processes),
                (key::CTRL, 119 | 113) => {
                    self.request = Some(Request::Close);
                    return;
                }
                (_, key::TAB) => {
                    self.tab(mods.shift());
                    return;
                }
                (_, key::ENTER | 32) => {
                    self.activate(self.focus);
                    return;
                }
                (key::NONE, _) => return self.graph_key(sym),
                _ => return,
            }
        }
        if self.focus == Hit::Search {
            let previous = self.query.value().to_owned();
            if text_field::key(&mut self.query, event) {
                if previous != self.query.value() {
                    self.rebuild(true);
                }
                return;
            }
            if matches!(sym, key::DOWN | key::ENTER) && !self.visible.is_empty() {
                self.select(0, KeyMods::NONE);
                self.reveal(0);
                return;
            }
        }
        if mods.alt() || mods.logo() || self.navigate_group(sym, mods) {
            return;
        }
        match (mods, sym) {
            (key::CTRL, 48) => self.reset_columns(),
            (key::CTRL, 102) => {
                self.open_search();
                self.query.select_all();
            }
            (key::CTRL, 97) => self.select_all(),
            (key::CTRL, 99) => self.copy(),
            (key::CTRL, 119 | 113) => self.request = Some(Request::Close),
            (_, key::TAB) => self.tab(mods.shift()),
            (_, key::ESC) if !self.query.is_empty() => self.activate(Hit::Clear),
            (_, key::ESC) if self.focus == Hit::Search => self.return_to_table(),
            (_, key::ESC) => {
                self.selection.clear();
                self.anchor = self.cursor;
                if !matches!(self.focus, Hit::Row(_)) {
                    self.return_to_table();
                }
            }
            (_, key::ENTER | 32) if !matches!(self.focus, Hit::None | Hit::Row(_)) => {
                self.activate(self.focus)
            }
            _ => self.list_key(sym, mods),
        }
    }
}

#[test]
fn retry_preserves_pause_and_filters() {
    let mut app = crate::tests::fixture();
    app.filter = 2;
    app.query.replace("worker");
    app.paused = true;
    app.error = Some("failed".into());
    app.activate(Hit::Reset);
    assert!(matches!(app.request, Some(Request::Retry)));
    assert!(app.loading && app.paused);
    assert_eq!((app.filter, app.query.value()), (2, "worker"));
    app.activate(Hit::Reset);
    assert!(app.query.is_empty() && app.filter == 0);
}
