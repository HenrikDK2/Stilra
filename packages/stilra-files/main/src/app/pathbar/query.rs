use std::{io, path::PathBuf};

use files_ops::{
    lanes::Priority,
    loader::{PathQuery, Task},
};

use crate::app::{App, navigation::Direction};

impl App {
    pub(in crate::app) fn path_submit(&mut self, complete: bool) {
        let Some(edit) = self.pathbar.edit.as_ref() else {
            return;
        };

        let value = edit.value();
        if super::super::network::is_address(value) {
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
            self.navigate(self.current().join(value), Direction::Visit);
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

    pub(in crate::app) fn path_completion(
        &mut self,
        result: io::Result<Option<PathBuf>>,
        query: PathQuery,
    ) {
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

    pub(in crate::app) fn path_expanded(&mut self, path: PathBuf, query: PathQuery) {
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
