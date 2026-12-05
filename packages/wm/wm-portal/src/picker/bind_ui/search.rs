use super::{BindOutcome, BindUi, Edit, Key, Reply, Zone};

use stilra_keymap::keysyms::{BACKSPACE, DOWN, ESCAPE, KP_ENTER, RETURN, TAB};

impl BindUi {
    pub(super) fn search_key(&mut self, key: &Key) -> (Reply, Option<BindOutcome>) {
        match key.sym {
            ESCAPE | RETURN | KP_ENTER | TAB | DOWN => {
                self.edit = Edit::None;
                self.zone = Zone::Rows;
                return (Reply::Redraw, None);
            }
            BACKSPACE => {
                self.query.pop();
            }
            _ if let Some(character) = key.text
                && !key.mods.ctrl()
                && !character.is_control()
                && self.query.len() < 256 =>
            {
                self.query.push(character);
            }

            _ => return (Reply::None, None),
        }

        let query = self.query.to_lowercase();
        self.matches.clear();
        self.matches
            .extend(self.items.iter().enumerate().filter_map(|(index, item)| {
                (item.description.to_lowercase().contains(&query)
                    || item.id.to_lowercase().contains(&query))
                .then_some(index)
            }));
        self.focus_row(0);
        self.hover = None;

        (Reply::Redraw, None)
    }
}
