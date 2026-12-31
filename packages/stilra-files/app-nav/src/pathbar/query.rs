use std::{io, path::PathBuf};

use files_ops::{
    lanes::Priority,
    loader::{PathQuery, Task},
};

use files_app_state::{App, Host};

use crate::navigation::Direction;

pub trait PathQueryImpl {
    fn path_submit(&mut self, complete: bool);
    fn path_completion(&mut self, result: io::Result<Option<PathBuf>>, query: PathQuery);
    fn path_expanded(&mut self, path: PathBuf, query: PathQuery);
}

impl<D: Host> PathQueryImpl for App<D> {
    fn path_submit(&mut self, complete: bool) {
        let Some(edit) = self.pathbar.edit.as_ref() else {
            return;
        };

        let value = edit.value();
        if files_network_ui::is_address(value) {
            if !complete {
                let address = value.to_owned();
                self.open_network(Some(&address));
            }
            return;
        }

        self.pathbar.request = self.pathbar.request.wrapping_add(1);
        self.pathbar.attempted_completion = complete;
        let expand = value.starts_with('~') || value.contains('$');

        if !expand && !complete {
            let target = resolve_submitted_path(self.current(), value);
            self.navigate(target, Direction::Visit);
            return;
        }

        let query = PathQuery {
            request: self.pathbar.request,
            value: value.to_owned(),
            complete,
        };

        if expand {
            let current = self.current().to_owned();
            self.lanes.load(
                self.navigation.generation,
                None,
                Priority::Visible,
                Task::ExpandPath(current, query),
            );
        } else {
            self.path_expanded(self.current().join(&query.value), query);
        }
    }

    fn path_completion(&mut self, result: io::Result<Option<PathBuf>>, query: PathQuery) {
        if !self.pathbar.query_active(&query) {
            return;
        }

        if let Some(value) = self.pathbar.edit.as_mut()
            && let Ok(Some(path)) = result
            && let Some(text) = path.to_str()
        {
            // Expansion can exceed the field limit. Never show a truncated path.
            let mut completed = stilra_app::ui::TextEdit::default();
            completed.replace(text);
            completed.insert('/');
            if completed.value().len() != text.len() + 1 {
                return;
            }

            *value = completed;
            value.restart_caret(stilra_app::wl::monotonic_ns());
            self.damage.add(self.layout.path);
            self.trace
                .emit(format_args!("files-path-completed path={:?}", path));
        }
    }

    fn path_expanded(&mut self, path: PathBuf, query: PathQuery) {
        if !self.pathbar.query_active(&query) {
            return;
        }

        if query.complete {
            self.lanes.load(
                self.navigation.generation,
                self.mounts.device(&path),
                Priority::Visible,
                Task::Complete(path, query),
            );
        } else {
            self.navigate(path, Direction::Visit);
        }
    }
}

/// Preserves the lossless current path when submitting an unchanged or child
/// path under a non-UTF-8 directory whose lossy display contains U+FFFD.
fn resolve_submitted_path(current: &std::path::Path, value: &str) -> PathBuf {
    let current_lossy = current.to_string_lossy();
    let trimmed_value = value.trim_end_matches('/');
    let trimmed_current = current_lossy.trim_end_matches('/');
    if !trimmed_current.is_empty() && trimmed_value == trimmed_current {
        return current.to_path_buf();
    }
    if current.to_str().is_none()
        && let Some(rest) = value
            .strip_prefix(trimmed_current)
            .and_then(|suffix| suffix.strip_prefix('/'))
    {
        return current.join(rest.trim_start_matches('/'));
    }
    current.join(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    #[test]
    fn non_utf8_current_path_survives_pathbar_enter() {
        let raw = PathBuf::from(OsStr::from_bytes(b"/tmp/dir_\xff"));
        let lossy = raw.to_string_lossy().into_owned();
        assert_eq!(resolve_submitted_path(&raw, &lossy), raw);
        assert_eq!(
            resolve_submitted_path(&raw, &format!("{lossy}/sub")),
            raw.join("sub")
        );
        assert_eq!(
            resolve_submitted_path(&raw, &format!("{lossy}//sub")),
            raw.join("sub")
        );
        assert_eq!(
            resolve_submitted_path(&raw, "/var/log"),
            PathBuf::from("/var/log")
        );
    }
}
