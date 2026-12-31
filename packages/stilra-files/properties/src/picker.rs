use files_ops::properties::{Edit, Properties};
use stilra_app::{
    keymap, text_field,
    ui::widgets::{Brush, Dropdown, DropdownSearch, PickerList},
    wl::{KeyEvent, PointerEvent},
};

use super::{State, actions::Target, pages::Page};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Application,
    Owner,
    Group,
}

pub(super) struct Picker {
    pub list: PickerList,
}

impl State {
    /// Feeds a wheel or touchpad frame to the open picker's pixel scroll; true when it moved.
    pub(super) fn scroll_pickers(&mut self, animate: bool, event: PointerEvent) -> bool {
        let feed = &mut self.scroll_feed;
        let mut apply = |window: &mut stilra_app::ui::widgets::ScrollWindow| {
            window.set_animate(animate);
            window.feed(|scroller| {
                feed.apply(scroller, event);
            })
        };

        let mut moved = false;

        if let Some(picker) = &mut self.picker {
            moved |= apply(picker.list.window_mut());
        }

        if let Some(picker) = &mut self.account_picker {
            picker.popup.clear_focus();
            moved |= apply(picker.popup.window_mut());
        }

        moved
    }

    /// Steps an open picker's glide to `now`: whether the rows moved, whether frames are due.
    pub(super) fn tick_pickers(&mut self, animate: bool, now: u64) -> (bool, bool) {
        let mut result = (false, false);
        let mut tick = |window: &mut stilra_app::ui::widgets::ScrollWindow| {
            window.set_animate(animate);
            let (moved, more) = window.tick(now);
            result = (result.0 | moved, result.1 | more);
        };

        if let Some(picker) = &mut self.picker {
            tick(picker.list.window_mut());
        }

        if let Some(picker) = &mut self.account_picker {
            tick(picker.popup.window_mut());
        }

        result
    }
}

impl Kind {
    fn accounts(self, data: &Properties) -> &[(u32, String)] {
        match self {
            Self::Owner => &data.accounts.users,
            Self::Group => &data.accounts.groups,
            Self::Application => &[],
        }
    }

    pub fn identity(self, data: &Properties) -> String {
        let ids = data.entries.iter().map(|entry| match self {
            Self::Group => entry.gid,
            _ => entry.uid,
        });
        let Some(id) = ids.clone().next() else {
            return "Unavailable".into();
        };

        if ids.into_iter().any(|other| other != id) {
            return "Mixed".into();
        }

        self.accounts(data)
            .iter()
            .find(|(account, _)| *account == id)
            .map_or_else(|| id.to_string(), |(_, name)| name.clone())
    }

    pub fn len(self, data: &Properties) -> usize {
        match self {
            Self::Application => data.choices.as_ref().map_or(0, |choices| choices.all.len()),
            _ => self.accounts(data).len(),
        }
    }

    fn label(self, data: &Properties, index: usize) -> Option<&str> {
        match self {
            Self::Application => Some(&data.choices.as_ref()?.all.get(index)?.name),
            _ => Some(&self.accounts(data).get(index)?.1),
        }
    }
}

impl Picker {
    pub fn new(data: &Properties) -> Self {
        Self {
            list: PickerList::new(Kind::Application.len(data)),
        }
    }

    pub fn paint(&self, brush: &mut Brush, state: &State, page: Page) {
        let Some(data) = state.data.as_ref() else {
            return;
        };

        self.list.paint_feedback(
            brush,
            page.0,
            "Choose the default application",
            |index| Kind::Application.label(data, index),
            (state.tint(Target::Back), |index| {
                state.tint(Target::Application(index))
            }),
        );
    }

    pub fn choose(&self, data: &Properties, index: usize) -> Option<Edit> {
        let choices = data.choices.as_ref()?;
        let app = choices.all.get(index)?.clone();

        Some(Edit::Default(choices.mime.clone(), Box::new(app)))
    }

    pub fn enter(&self, state: &State) -> Option<Edit> {
        self.choose(state.data.as_ref()?, self.list.selected()?)
    }
}

pub(super) struct AccountPicker {
    pub kind: Kind,
    popup: DropdownSearch,
    options: Vec<(Option<u32>, String)>,
    visible: Vec<usize>,
}

impl AccountPicker {
    pub(super) fn over_search(&self, page: Page, x: i32, y: i32) -> bool {
        let bounds = self
            .popup
            .bounds(page.owner(self.group()), self.visible.len());
        self.popup
            .search_bounds(bounds)
            .is_some_and(|field| field.contains(x, y))
    }

    pub(super) fn pointer(&mut self, text: &mut stilra_app::ui::Text, event: PointerEvent) -> bool {
        self.popup.searchable() && text_field::pointer(self.popup.search(), text, event)
    }

    pub(super) fn hit(&self, page: Page, x: i32, y: i32) -> Option<u32> {
        let bounds = self
            .popup
            .bounds(page.owner(self.group()), self.visible.len());
        let index = self.popup.hit(bounds, x, y)?;

        self.options[*self.visible.get(index)?].0
    }

    pub fn new(kind: Kind, data: &Properties) -> Self {
        let mut picker = Self {
            kind,
            popup: Dropdown::scrolling(kind.len(data) > 6),
            options: Vec::new(),
            visible: Vec::new(),
        };

        picker.options = picker.options(data);
        picker.filter();

        picker
    }

    pub fn group(&self) -> bool {
        matches!(self.kind, Kind::Group)
    }

    fn options(&self, data: &Properties) -> Vec<(Option<u32>, String)> {
        let mut users = Vec::new();
        let mut system = Vec::new();

        for (id, name) in self.kind.accounts(data) {
            let login = data.accounts.login_uids.contains(id)
                && (self.group() || data.accounts.interactive_users.contains(id));
            let list = if login { &mut users } else { &mut system };
            list.push((Some(*id), name.clone()));
        }

        users.sort_by(|(_, a), (_, b)| a.cmp(b));
        system.sort_by(|(_, a), (_, b)| a.cmp(b));

        if !system.is_empty() {
            users.push((
                None,
                if self.group() {
                    "System groups"
                } else {
                    "System accounts"
                }
                .into(),
            ));
            users.extend(system);
        }

        users
    }

    fn filter(&mut self) {
        self.visible.clear();
        let mut heading = None;

        for (index, (id, name)) in self.options.iter().enumerate() {
            if id.is_none() {
                heading = Some(index);
            } else if self.popup.matches(name) {
                self.visible.extend(heading.take());
                self.visible.push(index);
            }
        }

        self.popup.set_count(self.visible.len());
    }

    pub fn paint(&self, brush: &mut Brush, data: &Properties, page: Page, state: &State) {
        let rows: Vec<_> = self
            .visible
            .iter()
            .map(|&index| &self.options[index])
            .map(|(id, name)| (name.as_str(), id.is_some()))
            .collect();
        self.popup.paint_feedback(
            brush,
            page.owner(self.group()),
            &rows,
            &self.kind.identity(data),
            |index| {
                self.options[self.visible[index]]
                    .0
                    .map_or(0.0, |id| state.tint(Target::Account(id)))
            },
        );
    }

    pub fn contains(&self, page: Page, x: i32, y: i32) -> bool {
        self.popup
            .bounds(page.owner(self.group()), self.visible.len())
            .contains(x, y)
    }

    pub fn key(&mut self, event: KeyEvent) -> Option<u32> {
        match event.sym {
            keymap::UP | keymap::DOWN => {
                let enabled: Vec<_> = self
                    .visible
                    .iter()
                    .map(|&index| self.options[index].0.is_some())
                    .collect();
                self.popup.step(
                    if event.sym == keymap::UP { -1 } else { 1 },
                    &enabled,
                    stilra_sys::time::monotonic_ns(),
                );
            }
            keymap::ENTER => {
                return if let Some(index) = self.popup.focused() {
                    self.options[*self.visible.get(index)?].0
                } else {
                    self.visible.iter().find_map(|&index| self.options[index].0)
                };
            }
            _ if self.popup.searchable() => {
                text_field::key(self.popup.search(), event);
                self.popup.reset();
                self.filter();
            }
            _ => {}
        }

        None
    }

    pub fn edit(&self, state: &State, account: u32) -> Edit {
        Edit::Owner {
            paths: state.paths.clone(),
            uid: (!self.group()).then_some(account),
            gid: self.group().then_some(account),
            recursive: state.recursive,
        }
    }
}
