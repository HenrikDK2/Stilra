use files_ops::properties::{Edit, Properties};
use stilra_app::{
    keymap, text_field,
    ui::widgets::{Brush, Dropdown, DropdownSearch, PickerList},
    wl::KeyEvent,
};

use super::{State, pages::Page};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Application,
    Owner,
    Group,
}

pub(super) struct Picker {
    pub list: PickerList,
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

        self.list
            .paint(brush, page.0, "Choose the default application", |index| {
                Kind::Application.label(data, index)
            });
    }

    pub fn choose(&self, data: &Properties, index: usize) -> Option<Edit> {
        let choices = data.choices.as_ref()?;
        let app = choices.all.get(index)?.clone();

        Some(Edit::Default(choices.mime.clone(), Box::new(app)))
    }

    pub fn enter(&self, state: &State) -> Option<Edit> {
        self.choose(state.data.as_ref()?, self.list.selected()?)
    }

    pub fn click(&self, state: &State, page: Page, x: i32, y: i32) -> Option<Option<Edit>> {
        if PickerList::back(page.0).contains(x, y) {
            return Some(None);
        }

        let index = self.list.hit(page.0, x, y)?;

        self.choose(state.data.as_ref()?, index).map(Some)
    }
}

pub(super) struct AccountPicker {
    pub kind: Kind,
    popup: DropdownSearch,
}

impl AccountPicker {
    pub fn new(kind: Kind, data: &Properties) -> Self {
        Self {
            kind,
            popup: Dropdown::scrolling(kind.len(data) > 6),
        }
    }

    pub fn group(&self) -> bool {
        matches!(self.kind, Kind::Group)
    }

    fn options<'a>(&self, data: &'a Properties) -> Vec<(Option<u32>, &'a str)> {
        let mut users = Vec::new();
        let mut system = Vec::new();

        for (id, name) in self.kind.accounts(data) {
            if self.popup.matches(name) {
                let login = data.accounts.login_uids.contains(id)
                    && (self.group() || data.accounts.interactive_users.contains(id));
                let list = if login { &mut users } else { &mut system };
                list.push((Some(*id), name.as_str()));
            }
        }

        users.sort_by_key(|(_, name)| *name);
        system.sort_by_key(|(_, name)| *name);

        if !system.is_empty() {
            users.push((
                None,
                if self.group() {
                    "System groups"
                } else {
                    "System accounts"
                },
            ));
            users.extend(system);
        }

        users
    }

    pub fn paint(&self, brush: &mut Brush, data: &Properties, page: Page) {
        let rows: Vec<_> = self
            .options(data)
            .into_iter()
            .map(|(id, name)| (name, id.is_some()))
            .collect();
        self.popup.paint(
            brush,
            page.owner(self.group()),
            &rows,
            &self.kind.identity(data),
        );
    }

    pub fn click(&self, data: &Properties, page: Page, x: i32, y: i32) -> (bool, Option<u32>) {
        let options = self.options(data);
        let bounds = self.popup.bounds(page.owner(self.group()), options.len());
        let account = self
            .popup
            .hit(bounds, x, y)
            .and_then(|index| options.get(index)?.0);

        (bounds.contains(x, y), account)
    }

    pub fn scroll(&mut self, data: &Properties, step: i32) {
        self.popup.scroll(step, self.options(data).len());
    }

    pub fn key(&mut self, data: &Properties, event: KeyEvent) -> Option<u32> {
        match event.sym {
            keymap::UP | keymap::DOWN => {
                let enabled: Vec<_> = self
                    .options(data)
                    .iter()
                    .map(|(id, _)| id.is_some())
                    .collect();
                self.popup
                    .step(if event.sym == keymap::UP { -1 } else { 1 }, &enabled);
            }
            keymap::ENTER => {
                let options = self.options(data);
                return if let Some(index) = self.popup.focused() {
                    options.get(index)?.0
                } else {
                    options.iter().find_map(|(id, _)| *id)
                };
            }
            _ if self.popup.searchable() => {
                text_field::key(self.popup.search(), event);
                self.popup.reset();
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
