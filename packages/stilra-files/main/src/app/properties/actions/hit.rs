use stilra_app::ui::{
    interact::PointerHit,
    widgets::{DialogFrame, PickerList, Tabs},
};

use super::State;
use crate::app::properties::{
    pages::{Page, details::ALGORITHMS, footer_button},
    picker::Kind,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app::properties) enum Target {
    Close,
    Tab(usize),
    Back,
    Application(usize),
    Account(u32),
    Owner(bool),
    Permission(usize, usize),
    Scope,
    Apply,
    Containing,
    DefaultApp,
    StopScan,
    Calculate(usize),
    Copy(super::super::copy::Field),
    Storage,
}

impl State {
    pub(in crate::app::properties) fn tint(&self, key: Target) -> f32 {
        self.pointer.amount(key, self.pointer_sample)
    }

    pub(super) fn hit(&self, frame: DialogFrame, x: i32, y: i32) -> PointerHit<Target> {
        if frame.close().contains(x, y) {
            return PointerHit::Action(Target::Close);
        }

        let (labels, order) = self.visible_tabs();

        if let Some(tab) = Tabs::new(frame.tabs(), &labels, self.tab_position())
            .hit(x, y)
            .map(|position| order[position])
        {
            return PointerHit::Action(Target::Tab(tab));
        }

        let page = Page(frame.content());

        if self.can_edit_name() && page.name().contains(x, y)
            || self
                .account_picker
                .as_ref()
                .is_some_and(|picker| picker.over_search(page, x, y))
        {
            return PointerHit::Text;
        }

        self.action_at(frame, page, x, y)
            .map_or(PointerHit::None, PointerHit::Action)
    }

    fn action_at(&self, frame: DialogFrame, page: Page, x: i32, y: i32) -> Option<Target> {
        if self.work.editing {
            return None;
        }

        if let Some(picker) = &self.picker {
            if PickerList::back(page.0).contains(x, y) {
                return Some(Target::Back);
            }

            return picker.list.hit(page.0, x, y).map(Target::Application);
        }

        if let Some(picker) = &self.account_picker {
            return picker.hit(page, x, y).map(Target::Account);
        }

        if let Some(key) = self.copy.hit(x, y) {
            return Some(Target::Copy(key));
        }

        let inside = |area: stilra_app::ui::Rect| area.contains(x, y);

        match self.tab {
            0 => {
                let group = page.group(0, 2);
                let parent = self.paths[0].parent();

                if inside(group.button(0))
                    && parent.is_some()
                    && self.paths.iter().all(|path| path.parent() == parent)
                {
                    Some(Target::Containing)
                } else if inside(group.button(1))
                    && self
                        .data
                        .as_ref()
                        .is_some_and(|data| data.choices.is_some())
                {
                    Some(Target::DefaultApp)
                } else if self.work.scanning && inside(page.group(128, 3).button(2)) {
                    Some(Target::StopScan)
                } else {
                    None
                }
            }
            1 => {
                let data = self.data.as_ref()?;

                if self.changed_mask != 0 && inside(footer_button(frame)) {
                    return Some(Target::Apply);
                }

                for (group, kind) in [(false, Kind::Owner), (true, Kind::Group)] {
                    if inside(page.owner(group)) && kind.len(data) > 1 {
                        return Some(Target::Owner(group));
                    }
                }

                if data.entries.iter().all(|entry| entry.link.is_some()) {
                    return None;
                }

                if inside(page.row(336, 54))
                    && (data.entries.iter().any(|entry| entry.directory)
                        || data.entries.iter().all(|entry| entry.regular))
                {
                    return Some(Target::Scope);
                }

                (0..3).find_map(|class| {
                    (0..3)
                        .find(|&right| inside(page.permission(class, right)))
                        .map(|right| Target::Permission(class, right))
                })
            }
            2 => {
                let group = self.checksum_group(page)?;
                (0..ALGORITHMS.len())
                    .find(|&index| {
                        self.checksum_pending != Some(index)
                            && self.checksums[index].is_none()
                            && inside(group.button(index))
                    })
                    .map(Target::Calculate)
            }
            _ => (self.data.as_ref()?.storage.len() > 1 && inside(page.form(0, 40).action()))
                .then_some(Target::Storage),
        }
    }
}
