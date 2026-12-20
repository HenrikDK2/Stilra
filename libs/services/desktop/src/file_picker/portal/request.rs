use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use stilra_dbus::Value;
use stilra_os::filename::is_single_component;

use super::super::{DirectoryAction, FileType, Mode, PickerRequest};

/// Maximum filenames accepted in one `SaveFiles` portal request.
pub(super) const MAX_SAVE_FILES: usize = 1024;
/// Maximum file filters accepted in one portal request.
const MAX_FILTERS: usize = 64;
/// Maximum pattern/MIME rules accepted in one file filter.
const MAX_FILTER_RULES: usize = 128;

pub(super) struct Selection {
    pub filters: Vec<Value>,
    names: Vec<OsString>,
}

impl Selection {
    pub fn take_names(&mut self) -> Self {
        Self {
            filters: Vec::new(),
            names: std::mem::take(&mut self.names),
        }
    }

    pub fn resolve(
        &self,
        mode: Mode,
        paths: Vec<PathBuf>,
        cancelled: impl Fn() -> bool,
    ) -> std::io::Result<Vec<PathBuf>> {
        mode.validate_selection(&paths, &cancelled)?;
        let check = || {
            if cancelled() {
                Err(std::io::Error::from(std::io::ErrorKind::Interrupted))
            } else {
                Ok(())
            }
        };

        if self.names.is_empty() {
            return Ok(paths);
        }

        let Some(directory) = paths.first() else {
            return Ok(Vec::new());
        };

        let mut selected = Vec::with_capacity(self.names.len());
        let mut seen = HashSet::with_capacity(self.names.len());
        let mut next_suffix = HashMap::<&OsStr, usize>::new();

        for name in &self.names {
            check()?;
            let path = Path::new(name);
            let stem = path.file_stem().unwrap_or(name);
            let mut candidate = directory.join(name);

            if stilra_os::file_tree::entry_exists(&candidate)? || seen.contains(&candidate) {
                let mut number = *next_suffix.get(name.as_os_str()).unwrap_or(&1);

                loop {
                    check()?;
                    let mut unique = stem.to_os_string();
                    unique.push(format!(" ({number})"));

                    if let Some(extension) = path.extension() {
                        unique.push(".");
                        unique.push(extension);
                    }

                    candidate = directory.join(unique);
                    number = number
                        .checked_add(1)
                        .ok_or_else(|| std::io::Error::other("filename suffix overflow"))?;

                    if !seen.contains(&candidate)
                        && !stilra_os::file_tree::entry_exists(&candidate)?
                    {
                        break;
                    }
                }

                next_suffix.insert(name.as_os_str(), number);
            }

            seen.insert(candidate.clone());
            selected.push(candidate);
        }

        Ok(selected)
    }
}

pub(super) fn decode(method: &str, body: &[Value]) -> Option<(String, PickerRequest, Selection)> {
    let [
        Value::Path(handle),
        Value::String(_),
        Value::String(_),
        Value::String(_),
        options,
    ] = body
    else {
        return None;
    };
    let options = options.as_dict_sv().ok()?;
    let flag = |name| matches!(options.get(name), Some(Value::Bool(true)));
    let current_file = options
        .get("current_file")
        .and_then(|value| bytes(value))
        .map(PathBuf::from);
    let initial = current_file
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_owned)
        .or_else(|| {
            options
                .get("current_folder")
                .and_then(|value| bytes(value))
                .map(PathBuf::from)
        })
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"));
    let mut names = Vec::new();

    let mut request = match method {
        "OpenFile" if flag("directory") && flag("multiple") => {
            let mut request = PickerRequest::directory(initial, DirectoryAction::SelectFolder);
            request.mode = Mode::Directories;
            request
        }
        "OpenFile" if flag("directory") => {
            PickerRequest::directory(initial, DirectoryAction::SelectFolder)
        }
        "OpenFile" if flag("multiple") => PickerRequest::files(initial, Vec::new()).multiple(),
        "OpenFile" => PickerRequest::files(initial, Vec::new()),
        "SaveFile" => {
            let mut request = PickerRequest::files(initial, Vec::new());
            request.mode = Mode::SaveFile;
            request.name = match options.get("current_name") {
                Some(Value::String(name)) => OsString::from(name),
                _ => current_file
                    .as_deref()
                    .and_then(Path::file_name)
                    .map_or_else(OsString::new, ToOwned::to_owned),
            };
            request
        }
        "SaveFiles" => {
            let Value::Array(_, files) = options.get("files")? else {
                return None;
            };

            if files.is_empty() || files.len() > MAX_SAVE_FILES {
                return None;
            }

            names.reserve(files.len());
            for name in files {
                let name = bytes(name)?;

                if !is_single_component(&name) {
                    return None;
                }

                names.push(name);
            }

            PickerRequest::directory(initial, DirectoryAction::SaveHere)
        }
        _ => return None,
    };

    let mut accepted_filters = Vec::new();

    if !request.mode.directories_only() {
        let current = options.get("current_filter").copied();

        let filters = match options.get("filters") {
            Some(Value::Array(_, filters)) if !filters.is_empty() => filters.as_slice(),
            _ => current.map_or(&[][..], std::slice::from_ref),
        };

        if filters.len() > MAX_FILTERS {
            return None;
        }

        for item in filters {
            if let Some(file_type) = filter(item)? {
                request.types.push(file_type);
                accepted_filters.push(item.clone());

                if current == Some(item) {
                    request.filter = request.types.len();
                }
            }
        }
    }

    Some((
        handle.clone(),
        request,
        Selection {
            filters: accepted_filters,
            names,
        },
    ))
}

fn filter(value: &Value) -> Option<Option<FileType>> {
    let Value::Struct(fields) = value else {
        return Some(None);
    };

    let [Value::String(label), Value::Array(_, rules)] = fields.as_slice() else {
        return Some(None);
    };

    if rules.len() > MAX_FILTER_RULES {
        return None;
    }

    let mut patterns = Vec::new();
    let mut mimes = Vec::new();

    for rule in rules {
        if let Value::Struct(fields) = rule
            && let [Value::U32(kind), Value::String(rule)] = fields.as_slice()
        {
            match kind {
                0 => patterns.push(rule.clone()),
                1 => mimes.push(rule.clone()),
                _ => {}
            }
        }
    }

    Some(Some(
        FileType::new(label, [] as [&str; 0])
            .patterns(patterns)
            .mimes(mimes),
    ))
}

fn bytes(value: &Value) -> Option<OsString> {
    let Value::Array(_, bytes) = value else {
        return None;
    };

    let (Value::Byte(0), bytes) = bytes.split_last()? else {
        return None;
    };

    bytes
        .iter()
        .map(|byte| match byte {
            Value::Byte(byte) if *byte != 0 => Some(*byte),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .map(OsString::from_vec)
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
