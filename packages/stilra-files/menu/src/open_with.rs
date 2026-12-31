#[cfg(test)]
mod tests;

use std::sync::Arc;

use files_ops::apps::Choices;
use stilra_app::{
    ui::{
        TextEdit,
        widgets::{MenuAction, MenuItem, PopupItem},
    },
    wl::KeyEvent,
};
use stilra_desktop_entries::DesktopEntry;

#[derive(Default)]
pub struct OpenWith {
    pub choices: Option<Arc<Choices>>,
    pub query: TextEdit,
    pub matches: Vec<usize>,
    pub make_default: bool,
}

impl OpenWith {
    pub fn filter(&mut self) {
        self.matches.clear();
        if let Some(choices) = &self.choices {
            self.matches =
                stilra_desktop_search::search::rank_apps(&choices.all, self.query.value());
        }
    }

    pub fn edit(&mut self, event: KeyEvent) -> bool {
        if !stilra_app::text_field::key(&mut self.query, event) {
            return false;
        }

        self.filter();

        true
    }

    pub fn active_edit(&mut self) -> Option<&mut TextEdit> {
        self.choices.as_ref().map(|_| &mut self.query)
    }

    pub fn row_is_action(&self, index: usize) -> bool {
        self.choices.is_some() && (1..self.matches.len() + 2).contains(&index)
    }

    pub fn items(&self, focused: bool) -> Vec<MenuItem<'_>> {
        let Some(choices) = &self.choices else {
            return vec![MenuItem::Label("Loading…")];
        };

        let mut rows = vec![
            MenuItem::Field(&self.query, "Search", focused),
            MenuItem::Toggle("Set as default", self.make_default),
        ];
        rows.extend(self.matches.iter().map(|&index| {
            let app = &choices.all[index];
            MenuItem::Action(PopupItem::new(&app.name).application(&app.id))
        }));

        if self.matches.is_empty() {
            rows.push(MenuItem::Label("No matching applications"));
        }

        rows
    }

    pub fn choose(&mut self, action: MenuAction) -> Option<(DesktopEntry, Option<String>)> {
        let choices = self.choices.as_ref()?;

        match action {
            MenuAction::Toggle(1, value) => self.make_default = value,
            MenuAction::Activate(index) => {
                let app = self.matches.get(index.checked_sub(2)?)?;
                return Some((
                    choices.all[*app].clone(),
                    self.make_default.then(|| choices.mime.clone()),
                ));
            }
            _ => {}
        }

        None
    }
}
