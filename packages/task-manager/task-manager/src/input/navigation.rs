use super::cycle;
use crate::{App, Hit, table::Kind};
use stilra_app::{keymap as key, wl::KeyMods};

impl App {
    fn sorted_header(&self) -> Hit {
        if self.enabled(Hit::Column(self.sort)) {
            Hit::Column(self.sort)
        } else {
            Hit::Column(0)
        }
    }

    pub(crate) fn repair_focus(&mut self) {
        match self.focus {
            Hit::Column(_) if !self.enabled(self.focus) => self.focus = self.sorted_header(),
            Hit::Minimize if self.layout.minimize.is_empty() => self.focus = Hit::Close,
            Hit::Row(i) => self.reveal(i),
            Hit::Details | Hit::End | Hit::Reset if !self.enabled(self.focus) => {
                self.focus = self
                    .current()
                    .map_or_else(|| self.sorted_header(), Hit::Row);
            }
            Hit::Reset if !self.visible.is_empty() => self.focus_row(self.scroll.first()),
            _ => {}
        }
    }

    fn focus_row(&mut self, i: usize) {
        self.focus = Hit::Row(i);
        self.cursor = Some(self.row_key(i));
        self.anchor = self.anchor.or(self.cursor);
    }

    pub(super) fn return_to_table(&mut self) {
        if self.visible.is_empty() {
            self.focus = if self.enabled(Hit::Reset) {
                Hit::Reset
            } else {
                self.sorted_header()
            };
        } else {
            let index = self.current().unwrap_or(self.scroll.first());
            self.focus_row(index);
            self.reveal(index);
        }
    }

    pub(super) fn navigate_group(&mut self, sym: u32, mods: KeyMods) -> bool {
        if let Hit::Column(i) = self.focus {
            match (mods, sym) {
                (key::CTRL, key::LEFT | key::RIGHT) => {
                    self.size_column(i, if sym == key::LEFT { -8 } else { 8 });
                    return true;
                }
                (key::NONE, key::DOWN) => {
                    self.return_to_table();
                    return true;
                }
                (key::NONE, key::UP) => {
                    self.focus = Hit::Filter(self.filter);
                    return true;
                }
                _ => {}
            }
        }
        if matches!(self.focus, Hit::Filter(_)) && sym == key::DOWN {
            self.focus = self.sorted_header();
            return true;
        }
        if !matches!(self.focus, Hit::Column(_) | Hit::Filter(_))
            || !matches!(sym, key::LEFT | key::RIGHT | key::HOME | key::END)
            || mods != key::NONE
        {
            return false;
        }
        let items: Vec<_> = self
            .layout
            .controls()
            .map(|(hit, _)| hit)
            .filter(|hit| {
                matches!(
                    (self.focus, hit),
                    (Hit::Column(_), Hit::Column(_)) | (Hit::Filter(_), Hit::Filter(_))
                )
            })
            .collect();
        self.focus = match sym {
            key::HOME => items[0],
            key::END => items[items.len() - 1],
            _ => cycle(self.focus, &items, sym == key::LEFT),
        };
        true
    }

    pub(crate) fn toggle_group(&mut self, index: usize) {
        let root = self.row(index).key;
        self.focus_row(index);
        self.click = None;
        if !self.expanded.insert(root) {
            self.expanded.remove(&root);
        }
        self.rebuild(false);
    }

    pub(super) fn list_key(&mut self, sym: u32, mods: KeyMods) {
        let Some(last) = self.visible.len().checked_sub(1) else {
            return;
        };
        let index = self.current().unwrap_or(self.scroll.first());
        let page = self.layout.capacity();
        let kind = &self.visible[index].kind;
        let group = matches!(kind, Kind::Group(_));
        let open = group && self.expanded.contains(&self.row(index).key);
        let target = match sym {
            key::LEFT | key::RIGHT if !matches!(self.focus, Hit::Row(_)) => return,
            key::RIGHT if open => index + 1,
            key::LEFT if group && !open => return,
            key::LEFT | key::RIGHT | key::ENTER | 32 if group => {
                self.toggle_group(index);
                return;
            }
            key::DELETE | 0xff67 | 0xffc7 if group => return,
            key::LEFT => match kind {
                Kind::Member(branch) => branch.parent,
                _ => return,
            },
            key::RIGHT
                if self.visible.get(index + 1).is_some_and(
                    |row| matches!(row.kind, Kind::Member(b) if b.parent == index),
                ) =>
            {
                index + 1
            }
            key::DOWN if self.current().is_some() => (index + 1).min(last),
            key::DOWN => index,
            key::UP if index == 0 && mods == key::NONE && matches!(self.focus, Hit::Row(_)) => {
                self.focus = self.sorted_header();
                return;
            }
            key::UP => index.saturating_sub(1),
            key::HOME => 0,
            key::END => last,
            key::PAGE_UP => index.saturating_sub(page),
            key::PAGE_DOWN => (index + page).min(last),
            0xff67 | 0xffc7 if sym == 0xff67 || mods.shift() => {
                self.reveal(index);
                self.open_menu(
                    index,
                    self.layout.bounds.width / 4,
                    self.layout.row(index).center().1,
                );
                return;
            }
            key::DELETE if self.count() == 0 => return,
            key::ENTER | key::DELETE | 32 => {
                if sym == key::ENTER && !self.selected(index) {
                    self.select(index, KeyMods::NONE);
                } else if sym == 32 {
                    self.select(index, mods);
                }
                if sym == key::ENTER {
                    self.activate(Hit::Details);
                }
                if sym == key::DELETE {
                    self.activate(if mods.shift() { Hit::Item(6) } else { Hit::End });
                }
                return;
            }
            _ => return,
        };
        if mods.ctrl() && !mods.shift() {
            self.focus_row(target);
        } else {
            self.select(target, mods);
        }
        self.reveal(target);
    }
}
