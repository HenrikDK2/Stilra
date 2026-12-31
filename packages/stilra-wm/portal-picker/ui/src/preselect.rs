//! Resolve the last source against the current picker catalog.
use super::{
    data::Catalog,
    model::{Choice, Model, Tab},
};

use crate::source::Source;

impl Model {
    /// Selects the last shared `source` if it is still there and allowed.
    pub fn preselect(&mut self, source: Source, catalog: &Catalog) {
        let (tab, choice, focus) = match source {
            Source::Toplevel {
                app_id, title_glob, ..
            } => {
                let cards = self.cards(catalog);
                let Some((index, top)) = cards
                    .iter()
                    .enumerate()
                    .filter(|(_, top)| {
                        !top.excluded()
                            && top.app_id == app_id
                            && crate::glob::glob_matches(&title_glob, &top.title)
                    })
                    .max_by_key(|(_, top)| top.focus_serial)
                else {
                    return;
                };
                (Tab::Windows, Choice::Window(top.handle), index)
            }
            Source::Output { name } => {
                let focus = catalog
                    .outputs
                    .iter()
                    .position(|output| output.name == name);
                (
                    Tab::Screens,
                    Choice::Output(name),
                    focus.unwrap_or_default(),
                )
            }
            Source::Ultrawide { output, part } => {
                let focus = catalog.outputs.iter().position(|item| item.name == output);
                (
                    Tab::Screens,
                    Choice::Ultrawide(output, part),
                    focus.unwrap_or_default(),
                )
            }
            Source::Region { .. } => (Tab::Region, Choice::Region(source), 0),
        };

        if self.context.allows(tab) && self.selectable(catalog, &choice) {
            self.tab = tab;
            self.focus = focus;
            self.choice = Some(choice);
        }
    }
}
