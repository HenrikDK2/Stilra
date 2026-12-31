use std::path::PathBuf;

use files_dialogs::names::{ListingView, NameEdit, place_new, wrapped_motion};
use files_ops::fileops::{Job, Kind};
use stilra_app::{ui::TextEdit, wl::KeyEvent};
use stilra_os_files::filename::is_single_component;

use files_app_state::{App, Host};
use files_menu::bindings;

use super::{OpsUiImpl, queue::QueueImpl};

pub trait NamesImpl {
    fn reconcile_rename(&mut self);
    fn rename_contains(&self, x: i32, y: i32) -> bool;
    fn finish_name_on_click_away(&mut self);
    fn renaming_lines(&mut self, width: i32) -> Option<usize>;
    fn selected_at_most_one(&self) -> bool;
    fn selected_single_matches(&self, expected: &std::path::Path) -> bool;
    fn begin_rename(&mut self);
    fn rename_row(&mut self, row: usize, path: PathBuf);
    fn begin_folder(&mut self);
    fn begin_file(&mut self);
    fn begin_create(&mut self, kind: Kind, name: &str);
    fn name_key(&mut self, event: KeyEvent) -> bool;
    fn commit_name(&mut self, step: isize);
    fn dismiss_name(&mut self);
}

impl<D: Host> NamesImpl for App<D> {
    /// The row being renamed and its editor, while one is open.
    fn reconcile_rename(&mut self) {
        if self.ops.name.as_ref().is_some_and(|name| {
            name.create == Kind::Rename && name.row(&self.list.entries).is_none()
        }) {
            self.dismiss_name();
        }
    }

    fn rename_contains(&self, x: i32, y: i32) -> bool {
        self.ops.name.as_ref().is_some_and(|name| {
            name.contains(self.layout, self.list.scroll, &self.list.entries, x, y)
        })
    }

    /// Exits an active inline rename/create when the user clicks outside its edit box.
    /// Commits a valid name (matching Properties rename behavior) or dismisses an invalid one.
    fn finish_name_on_click_away(&mut self) {
        let Some(name) = self.ops.name.as_ref() else {
            return;
        };

        if is_single_component(name.edit.value().as_ref()) {
            self.commit_name(0);
        } else {
            self.dismiss_name();
        }
    }

    /// Wrapped line count of the open name editor at a caption label width.
    fn renaming_lines(&mut self, width: i32) -> Option<usize> {
        let scale = self.window.target.scale();
        let name = self.ops.name.as_ref()?;

        Some(name.edit.wrapped_lines(&mut self.text, width, scale))
    }

    fn selected_at_most_one(&self) -> bool {
        if self.input.sidebar_focused {
            return true;
        }
        let entries = &self.list.entries;
        entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| entries.selected(id) && entries.name(id).is_some())
            .take(2)
            .count()
            <= 1
    }

    fn selected_single_matches(&self, expected: &std::path::Path) -> bool {
        if self.input.sidebar_focused {
            return false;
        }
        let entries = &self.list.entries;
        let mut selected = entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| entries.selected(id))
            .filter_map(|id| entries.path(self.current(), id));
        let Some(first) = selected.next() else {
            return false;
        };
        selected.next().is_none() && first == expected
    }

    fn begin_rename(&mut self) {
        let Some(row) = self.list.cursor else {
            return;
        };

        let Some((path, _)) = self.row_path(row) else {
            return;
        };

        if !self.selected_single_matches(&path) {
            return;
        }

        self.rename_row(row, path);
    }

    fn rename_row(&mut self, row: usize, path: PathBuf) {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let prefix = path.file_stem().unwrap_or_default().to_string_lossy().len();
        let target = self.list.entries.visible().get(row).copied();
        self.ops.name = Some(NameEdit {
            path,
            target,
            placeholder: None,
            create: Kind::Rename,
            edit: TextEdit::new(name, prefix),
        });
        self.operation_damage();
    }

    fn begin_folder(&mut self) {
        self.begin_create(Kind::Folder, "New folder");
    }

    fn begin_file(&mut self) {
        self.begin_create(Kind::File, "New file");
    }

    fn begin_create(&mut self, kind: Kind, name: &str) {
        if self.search.active() && self.close_filter() {
            self.apply_filter();
            self.damage.add(self.layout.path);
        }

        self.dismiss_name();
        let name = name.to_owned();
        let prefix = name.len();
        let entry_kind = if kind == Kind::Folder {
            files_core::Kind::Directory
        } else {
            files_core::Kind::File
        };
        let sort = self.settings.sort;
        let hidden = self.settings.hidden;
        let filter = self.filter.query.as_ref().map_or("", TextEdit::value);
        let folders_only = self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.mode().directories_only());
        let view = ListingView {
            sort,
            hidden,
            filter,
            folders_only,
        };
        let (placeholder, row) = match place_new(&mut self.list.entries, &name, entry_kind, view) {
            Some((id, row)) => (Some(id), Some(row)),
            None => (None, None),
        };
        self.ops.name = Some(NameEdit {
            path: self.current().to_owned(),
            target: placeholder,
            placeholder,
            create: kind,
            edit: TextEdit::new(name, prefix),
        });

        if let Some(row) = row {
            self.list.choose(row, self.layout, false, false);
        }

        self.operation_damage();
    }

    fn dismiss_name(&mut self) {
        let Some(name) = self.ops.name.take() else {
            return;
        };

        if let Some(id) = name.placeholder {
            let focus = crate::app::filter::Focus::capture(&self.list);
            self.list.entries.remove(id);
            self.list.entries.clear_selection();
            self.finish_removal(focus);
        }

        self.operation_damage();
    }

    fn name_key(&mut self, event: KeyEvent) -> bool {
        let Some(name) = self.ops.name.as_mut() else {
            return false;
        };

        match event.sym {
            bindings::ESC => self.dismiss_name(),
            bindings::ENTER => self.commit_name(0),
            sym if event.mods.reverse_tab(sym) => self.commit_name(-1),
            bindings::TAB => self.commit_name(1),
            _ if wrapped_motion(&mut name.edit, &mut self.text, event) => {}
            _ => {
                stilra_app::text_field::key(&mut name.edit, event);
            }
        }

        self.operation_damage();

        true
    }

    fn commit_name(&mut self, step: isize) {
        let Some(name) = self.ops.name.as_ref() else {
            return;
        };

        let value = name.edit.value();

        if !is_single_component(value.as_ref()) {
            self.report("Enter a single file or folder name".into());
            return;
        }

        let renaming = name.create == Kind::Rename;
        let row = name.row(&self.list.entries).filter(|_| renaming);
        if renaming && row.is_none() {
            self.dismiss_name();
            return;
        }

        let job = if renaming {
            (name
                .path
                .file_name()
                .map(|name| name.to_string_lossy())
                .as_deref()
                != Some(value))
            .then(|| {
                Job::new(
                    Kind::Rename,
                    vec![name.path.clone()],
                    Some(name.path.with_file_name(value)),
                )
            })
        } else {
            Some(Job::new(name.create, vec![name.path.join(value)], None))
        };

        let created = job
            .as_ref()
            .filter(|_| !renaming)
            .map(|job| super::Creation {
                path: name.path.join(value),
                progress: job.progress.clone(),
                completed: false,
            });
        self.dismiss_name();
        if let Some(job) = job
            && self.enqueue(job)
        {
            self.ops.created = created;
        }

        if step != 0
            && let Some(next) = row.and_then(|row| row.checked_add_signed(step))
            && let Some((path, _)) = self.row_path(next)
        {
            self.list.choose(next, self.layout, false, false);
            self.rename_row(next, path);
        }
    }
}
