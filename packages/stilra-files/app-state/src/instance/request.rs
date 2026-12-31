//! Window opening and reveal/properties requests.

use std::{collections::BTreeMap, ffi::OsString, path::PathBuf, process::Command};

use files_view::theme::Settings;

use super::Shared;

#[derive(Clone, Copy)]
pub enum Action {
    Folders,
    Items,
    Properties,
}

pub struct WindowRequest {
    pub directory: PathBuf,
    pub picker: Option<stilra_desktop_picker::file_picker::PickerRequest>,
    pub names: Vec<OsString>,
    pub properties: bool,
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
    pub fn names(&self) -> &[OsString] {
        &self.names
    }
}

impl Action {
    pub fn windows(self, paths: Vec<PathBuf>) -> Vec<WindowRequest> {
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

pub struct WindowRequests {
    pub shared: Shared,
    pub initial: Option<WindowRequest>,
    pub properties: Option<PropertiesRequest>,
}

pub struct PropertiesRequest {
    pub generation: u64,
    pub names: Vec<OsString>,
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
