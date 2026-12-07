//! Resolve the last source against the current picker catalog.
use super::{
    data::Catalog,
    host::Host,
    layout::Layout,
    model::{Choice, Model, Tab},
};

use crate::grants::source::Source;

impl Host {
    pub(super) fn preselect(&mut self) -> bool {
        let (Some(link), Some(active)) = (&self.link, &mut self.active) else {
            return false;
        };

        let Some(surface) = &active.surface else {
            return false;
        };

        let size = surface.size();

        if !link.state.feed.seen || size.is_empty() {
            return false;
        }

        if active.initialized {
            return false;
        }

        active.initialized = true;
        let catalog = &link.state.feed.catalog;
        let model = &mut active.model;
        model.first_source(catalog);

        if let Some(source) = active.preselect.take() {
            let default_tab = model.tab;
            model.preselect(source, catalog);

            if model.tab != Tab::Region {
                let layout = Layout::new(size.width as i32, size.height as i32, model, catalog);

                if layout.grid.reveal(model.focus, 0) > 0 {
                    model.tab = default_tab;
                    model.first_source(catalog);
                }
            }
        }

        true
    }
}

impl Model {
    fn preselect(&mut self, source: Source, catalog: &Catalog) {
        let (tab, choice, focus) = match source {
            Source::Toplevel {
                app_id, title_glob, ..
            } => {
                let cards = self.cards(catalog);
                let Some((index, card)) = cards
                    .iter()
                    .enumerate()
                    .filter(|(_, card)| {
                        let top = card.toplevel;
                        !top.excluded()
                            && top.app_id == app_id
                            && crate::stream::resolve::glob_matches(&title_glob, &top.title)
                    })
                    .max_by_key(|(_, card)| card.toplevel.focus_serial)
                else {
                    return;
                };
                (Tab::Windows, Choice::Window(card.toplevel.handle), index)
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
