use super::{BindOutcome, BindUi, Edit, Key, Reply, Zone};

use stilra_keymap::keysyms::{DOWN, ESCAPE, KP_ENTER, RETURN, TAB};

impl BindUi {
    pub(super) fn search_key(&mut self, key: &Key) -> (Reply, Option<BindOutcome>) {
        match key.sym {
            ESCAPE | RETURN | KP_ENTER | TAB | DOWN => {
                self.edit = Edit::None;
                self.zone = Zone::Rows;
                return (Reply::Redraw, None);
            }
            _ if key.text.is_some_and(|character| {
                !key.mods.ctrl()
                    && !character.is_control()
                    && self.query.value().len() - self.query.selection().len()
                        + character.len_utf8()
                        > 256
            }) =>
            {
                return (Reply::None, None);
            }

            _ if stilra_app::text_field::key_parts(
                &mut self.query,
                key.sym,
                key.text,
                key.mods,
            ) => {}

            _ => return (Reply::None, None),
        }

        self.refresh_search();

        (Reply::Redraw, None)
    }

    pub(in crate::picker) fn refresh_search(&mut self) {
        let query = self.query.value().to_lowercase();
        self.matches.clear();
        self.matches
            .extend(self.items.iter().enumerate().filter_map(|(index, item)| {
                (item.description.to_lowercase().contains(&query)
                    || item.id.to_lowercase().contains(&query))
                .then_some(index)
            }));
        self.focus_row(0);
        self.feedback = stilra_ui::interact::PointerFeedback::default();
    }

    pub(in crate::picker) fn search_field(&mut self) -> (&mut stilra_ui::TextEdit, bool) {
        (&mut self.query, self.edit == Edit::Search)
    }

    pub(in crate::picker) fn focus_search(&mut self) {
        self.feedback.track(None, stilra_wlclient::monotonic_ns());
        self.edit = Edit::Search;
    }
}
