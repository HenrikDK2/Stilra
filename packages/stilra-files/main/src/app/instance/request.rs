use files_app_ops::prelude::*;
use std::ffi::OsString;

use files_app_state::instance::PropertiesRequest;

use super::super::App;

impl App {
    pub(in super::super) fn apply_window_request(&mut self) {
        if let Some(request) = self.instance.initial.take() {
            if self.navigation.pending.is_some() {
                self.instance.initial = Some(request);
                return;
            }

            if self.navigation.installed(&request.directory) {
                self.reveal_requested(&request.names);

                if request.properties {
                    self.instance.properties = Some(PropertiesRequest {
                        generation: self.navigation.generation,
                        names: request.names,
                    });
                }
            }
        }

        if self
            .instance
            .properties
            .as_ref()
            .is_some_and(|request| request.generation != self.navigation.generation)
        {
            self.instance.properties = None;
        } else if self.navigation.metadata.is_none()
            && !self.navigation.inflight_metadata
            && let Some(request) = self.instance.properties.take()
        {
            self.show_requested_properties(&request.names);
        }
    }

    fn reveal_requested(&mut self, names: &[OsString]) {
        if names.is_empty() {
            return;
        }

        if !self.settings.hidden
            && names
                .iter()
                .any(|name| name.as_encoded_bytes().starts_with(b"."))
        {
            self.settings.hidden = true;
            self.apply_filter();
        }

        let mut first = None;

        for name in names {
            if let Some(id) = self.list.entries.find(name)
                && !self.list.entries.selected(id)
            {
                self.list.entries.select(id, true);
                first = first.or(Some(id));
            }
        }

        if let Some(index) = self
            .list
            .entries
            .visible()
            .iter()
            .position(|id| Some(*id) == first)
        {
            self.list.cursor = Some(index);
            self.list.anchor = Some(index);
            self.list.scroll = self.layout.list.reveal(index, self.list.scroll);
        }

        self.trace.emit(format_args!(
            "files-revealed n={}",
            self.list.entries.selection().count()
        ));
    }

    fn show_requested_properties(&mut self, names: &[OsString]) {
        let paths = names
            .iter()
            .map(|name| self.current().join(name))
            .collect::<Vec<_>>();

        if paths.is_empty() {
            let current = self.current().to_owned();
            self.show_properties(current);
        } else {
            self.show_selection_properties(paths);
        }
    }
}
