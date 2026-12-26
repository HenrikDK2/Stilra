use std::{collections::BTreeMap, ffi::OsString, path::PathBuf, process::Command};

use super::{
    super::{App, theme::Settings},
    Shared,
};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Folders,
    Items,
    Properties,
}

pub(in super::super) struct WindowRequest {
    pub directory: PathBuf,
    pub picker: Option<stilra_desktop::file_picker::PickerRequest>,
    names: Vec<OsString>,
    properties: bool,
}

impl WindowRequest {
    pub fn folder(directory: PathBuf) -> Self {
        Self {
            directory,
            picker: None,
            names: Vec::new(),
            properties: false,
        }
    }

    #[cfg(test)]
    pub(super) fn names(&self) -> &[OsString] {
        &self.names
    }
}

impl Action {
    pub(super) fn windows(self, paths: Vec<PathBuf>) -> Vec<WindowRequest> {
        let mut directories = BTreeMap::<PathBuf, Vec<OsString>>::new();

        for path in paths {
            match (self, path.parent(), path.file_name()) {
                (Self::Folders, _, _) | (_, None, _) | (_, _, None) => {
                    directories.entry(path).or_default();
                }
                (_, Some(parent), Some(name)) => {
                    directories
                        .entry(parent.to_owned())
                        .or_default()
                        .push(name.to_owned());
                }
            }
        }

        directories
            .into_iter()
            .map(|(directory, mut names)| {
                names.sort_unstable();
                names.dedup();
                WindowRequest {
                    directory,
                    picker: None,
                    names,
                    properties: matches!(self, Self::Properties),
                }
            })
            .collect()
    }
}

pub(in super::super) struct WindowRequests {
    shared: Shared,
    initial: Option<WindowRequest>,
    properties: Option<PropertiesRequest>,
}

struct PropertiesRequest {
    generation: u64,
    names: Vec<OsString>,
}

impl WindowRequests {
    pub fn new(shared: Shared, request: WindowRequest) -> Self {
        Self {
            shared,
            initial: Some(request),
            properties: None,
        }
    }

    pub fn apply_preferences(&self, settings: &mut Settings) {
        self.shared.preferences().apply(settings);
    }

    pub fn remember(&self, key: &str, value: &'static str) {
        self.shared.preferences().remember(key, value);
    }

    pub fn remember_details_widths(&self, widths: [i32; 4]) {
        self.shared.preferences().remember_details_widths(widths);
    }

    pub fn remember_sidebar_width(&self, width: i32) {
        self.shared.preferences().remember_sidebar_width(width);
    }

    pub fn open(&self, path: PathBuf) {
        let mut openings = self.shared.0.openings.borrow_mut();
        if openings.len() < super::bus::MAX_PENDING_REQUESTS {
            openings.push_back(WindowRequest::folder(path));
        }
    }

    pub fn restore_in_child(&self, command: &mut Command) {
        self.shared.0.signals.borrow().restore_in_child(command);
    }
}

impl App {
    pub(in super::super) fn apply_window_request(&mut self) {
        if let Some(request) = self.instance.initial.take() {
            if self.navigation.pending.is_some() {
                self.instance.initial = Some(request);
                return;
            }

            if self.navigation.installed_generation == Some(self.navigation.generation)
                && self.current() == request.directory
            {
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
            self.show_properties(self.current().to_owned());
        } else {
            self.show_selection_properties(paths);
        }
    }
}
