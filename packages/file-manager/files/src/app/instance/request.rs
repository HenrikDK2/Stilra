use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use super::{super::App, Shared};
use files_core::Kind;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Folders,
    Items,
    Properties,
}

pub(in super::super) struct WindowRequest {
    pub directory: PathBuf,
    names: Vec<OsString>,
    properties: bool,
}

impl WindowRequest {
    pub fn folder(directory: PathBuf) -> Self {
        Self {
            directory,
            names: Vec::new(),
            properties: false,
        }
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

    pub fn open(&self, path: PathBuf) {
        self.shared
            .0
            .openings
            .borrow_mut()
            .push_back(WindowRequest::folder(path));
    }

    pub fn restore_in_child(&self, command: &mut Command) {
        self.shared.0.signals.borrow().restore_in_child(command);
    }

    pub fn track(&self, child: stilra_desktop::AppChild) {
        self.shared.0.children.borrow_mut().push(child);
        self.shared.reap();
    }
}

impl App {
    pub(in super::super) fn apply_window_request(&mut self) {
        if let Some(request) = self.instance.initial.take() {
            if self.navigation.pending.is_some() {
                self.instance.initial = Some(request);
                return;
            }

            if self.pending_list_trace.is_some() && self.current() == request.directory {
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
        let entries = &self.list.entries;
        let mut selected = names.iter().filter_map(|name| entries.find(name));

        let label = match (names, selected.next()) {
            ([], _) => format!("Folder properties · {}", self.current().display()),
            ([name], Some(id)) => {
                let kind = match entries.kind(id) {
                    Some(Kind::Directory) => "Folder",
                    Some(Kind::Link) => "Symbolic link",
                    Some(Kind::File) => "File",
                    _ => "Item",
                };

                let name = Path::new(name).display();

                match entries.size(id) {
                    Some(size) if entries.kind(id) == Some(Kind::File) => {
                        format!(
                            "Properties · {name} · {kind} · {}",
                            super::super::list::bytes(size)
                        )
                    }
                    _ => format!("Properties · {name} · {kind}"),
                }
            }
            (_, Some(_)) => format!("Properties · {} items", 1 + selected.count()),
            _ => "Could not find the requested items".to_owned(),
        };

        self.trace.emit(format_args!("files-properties {label}"));
        self.report(label);
    }
}
