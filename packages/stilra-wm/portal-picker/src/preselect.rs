//! The picker host's half of preselection: wait for the catalog and size.
use super::{host::Host, layout::Layout, model::Tab};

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
