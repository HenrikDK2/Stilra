use files_ops::properties::{Edit, Properties};
use stilra_app::ui::widgets::{Brush, PickerList};

use super::{State, pages::Page};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Application,
    Owner,
    Group,
}

pub(super) struct Picker {
    kind: Kind,
    pub list: PickerList,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Application => "Choose the default application",
            Self::Owner => "Choose an owner",
            Self::Group => "Choose a group",
        }
    }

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
    pub fn new(kind: Kind, data: &Properties) -> Self {
        Self {
            kind,
            list: PickerList::new(kind.len(data)),
        }
    }

    pub fn paint(&self, brush: &mut Brush, state: &State, page: Page) {
        let Some(data) = state.data.as_ref() else {
            return;
        };

        self.list.paint(brush, page.0, self.kind.title(), |index| {
            self.kind.label(data, index)
        });
    }

    pub fn choose(&self, data: &Properties, index: usize, state: &State) -> Option<Edit> {
        match self.kind {
            Kind::Application => {
                let choices = data.choices.as_ref()?;
                let app = choices.all.get(index)?.clone();
                Some(Edit::Default(choices.mime.clone(), Box::new(app)))
            }
            Kind::Owner | Kind::Group => {
                let (id, _) = self.kind.accounts(data).get(index)?;
                Some(Edit::Owner {
                    paths: state.paths.clone(),
                    uid: matches!(self.kind, Kind::Owner).then_some(*id),
                    gid: matches!(self.kind, Kind::Group).then_some(*id),
                    recursive: state.recursive,
                })
            }
        }
    }

    pub fn enter(&self, state: &State) -> Option<Edit> {
        self.choose(state.data.as_ref()?, self.list.selected()?, state)
    }

    pub fn click(&self, state: &State, page: Page, x: i32, y: i32) -> Option<Option<Edit>> {
        if PickerList::back(page.0).contains(x, y) {
            return Some(None);
        }

        let index = self.list.hit(page.0, x, y)?;

        self.choose(state.data.as_ref()?, index, state).map(Some)
    }
}
