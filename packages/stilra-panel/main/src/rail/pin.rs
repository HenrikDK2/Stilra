//! Saves app pins in the shared configuration.

use std::path::Path;

use crate::{Content, State, config};
pub(crate) use panel_rail_tray::pin::Edit;

impl State {
    pub(crate) fn edit_pin(
        &mut self,
        content: &mut Content,
        path: Option<&Path>,
        output: u32,
        edit: Edit,
    ) {
        let Some(path) = path else {
            return;
        };

        let apps = self
            .screens
            .get_mut(output)
            .and_then(|screen| screen.rail.as_ref())
            .map(|rail| rail.plan.apps.as_slice());

        if panel_rail_tray::pin::edit_dock(path, apps, &mut content.dock, edit) {
            self.apply_config(content, config::load(Some(path)));
            self.desktop.changed = true;
        }
    }
}
